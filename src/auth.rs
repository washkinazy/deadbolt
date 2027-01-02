//! Linux-PAM application ABI and storage for application-owned credentials.
#![allow(unsafe_code)]

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    mem::MaybeUninit,
    os::unix::fs::MetadataExt,
    path::Path,
    ptr,
};

use anyhow::{Context, Result, ensure};
use rustix::process::{DumpableBehavior, geteuid, getuid, set_dumpable_behavior};

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_USER: c_int = 2;
const PAM_DISALLOW_NULL_AUTHTOK: c_int = 0x0001;
pub const PASSWORD_CAPACITY: usize = 512;
const SERVICE: &CStr = c"system-auth";

#[repr(C)]
struct Message {
    style: c_int,
    _text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

type Converse =
    unsafe extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int;

#[repr(C)]
struct Conversation {
    callback: Converse,
    data: *mut c_void,
}

// Link the Linux-PAM runtime soname, so a local build does not need PAM headers or a symlink.
#[link(name = "libpam.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_get_item(handle: *mut c_void, item: c_int, value: *mut *const c_void) -> c_int;

    #[cfg(test)]
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        conversation: *const Conversation,
        confdir: *const c_char,
        handle: *mut *mut c_void,
    ) -> c_int;
}

unsafe extern "C" {
    fn explicit_bzero(data: *mut c_void, len: usize);
}

fn wipe(bytes: &mut [u8]) {
    // SAFETY: The slice identifies writable memory for its entire length.
    unsafe { explicit_bzero(bytes.as_mut_ptr().cast(), bytes.len()) }
}

pub fn wipe_text(bytes: &mut [u8]) {
    wipe(bytes);
}

pub struct Password {
    // Heap allocation keeps the buffer at one address when the value moves to the PAM worker.
    bytes: Box<[u8; PASSWORD_CAPACITY]>,
    len: usize,
}

impl Default for Password {
    fn default() -> Self {
        Self {
            bytes: Box::new([0; PASSWORD_CAPACITY]),
            len: 0,
        }
    }
}

impl Password {
    pub fn push(&mut self, text: &str) -> bool {
        if text.is_empty()
            || text.len() > PASSWORD_CAPACITY - 1 - self.len
            || text.chars().any(char::is_control)
        {
            return false;
        }
        self.bytes[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        true
    }

    pub fn pop(&mut self) {
        if self.len > 0 {
            let previous = self.len;
            self.len -= 1;
            while self.bytes[self.len] & 0xc0 == 0x80 {
                self.len -= 1;
            }
            wipe(&mut self.bytes[self.len..previous]);
        }
    }

    pub fn clear(&mut self) {
        wipe(&mut self.bytes[..self.len]);
        self.len = 0;
    }

    pub fn len_chars(&self) -> usize {
        self.bytes[..self.len]
            .iter()
            .filter(|byte| *byte & 0xc0 != 0x80)
            .count()
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        wipe(self.bytes.as_mut_slice());
    }
}

#[derive(Clone)]
pub struct Policy {
    user: CString,
    #[cfg(test)]
    fixture: Option<CString>,
}

impl Policy {
    pub fn system() -> Result<Self> {
        let uid = getuid();
        ensure!(
            !uid.is_root() && uid == geteuid(),
            "run Waytumbler as the logged-in user"
        );
        let path = Path::new("/etc/pam.d/system-auth");
        let metadata = fs::metadata(path).context("read Fedora's system-auth PAM policy")?;
        ensure!(
            metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0,
            "system-auth must be a root-owned PAM policy"
        );
        set_dumpable_behavior(DumpableBehavior::NotDumpable)
            .context("protect Waytumbler's password memory from core dumps and tracing")?;
        Ok(Self {
            user: account(uid.as_raw())?,
            #[cfg(test)]
            fixture: None,
        })
    }

    #[cfg(test)]
    pub fn fixture(directory: &Path) -> Result<Self> {
        use std::os::unix::ffi::OsStrExt;
        Ok(Self {
            user: account(getuid().as_raw())?,
            fixture: Some(CString::new(directory.as_os_str().as_bytes())?),
        })
    }

    pub fn authenticate(&self, password: Password) -> bool {
        if password.is_empty() {
            return false;
        }

        let mut state = Prompt {
            password: &password,
            offered: false,
        };
        let conversation = Conversation {
            callback: converse,
            data: ptr::from_mut(&mut state).cast(),
        };
        let mut handle = ptr::null_mut();

        // SAFETY: All pointers remain valid until pam_end. The handle belongs solely to this
        // transaction and thread. PAM calls converse synchronously with its supplied data.
        unsafe {
            #[cfg(test)]
            let status = if let Some(directory) = &self.fixture {
                pam_start_confdir(
                    SERVICE.as_ptr(),
                    self.user.as_ptr(),
                    &conversation,
                    directory.as_ptr(),
                    &mut handle,
                )
            } else {
                pam_start(
                    SERVICE.as_ptr(),
                    self.user.as_ptr(),
                    &conversation,
                    &mut handle,
                )
            };
            #[cfg(not(test))]
            let status = pam_start(
                SERVICE.as_ptr(),
                self.user.as_ptr(),
                &conversation,
                &mut handle,
            );

            if status != PAM_SUCCESS || handle.is_null() {
                return false;
            }
            let mut status = pam_authenticate(handle, PAM_DISALLOW_NULL_AUTHTOK);
            if status == PAM_SUCCESS {
                status = pam_acct_mgmt(handle, PAM_DISALLOW_NULL_AUTHTOK);
            }
            let mut user = ptr::null();
            let expected_user = status == PAM_SUCCESS
                && pam_get_item(handle, PAM_USER, &mut user) == PAM_SUCCESS
                && !user.is_null()
                && CStr::from_ptr(user.cast()) == self.user.as_c_str();
            if status == PAM_SUCCESS && !expected_user {
                status = PAM_CONV_ERR;
            }
            let ended = pam_end(handle, status);
            expected_user && ended == PAM_SUCCESS
        }
    }
}

fn account(uid: libc::uid_t) -> Result<CString> {
    let mut entry = MaybeUninit::<libc::passwd>::uninit();
    let mut storage = vec![0_u8; 64 * 1024];
    let mut result = ptr::null_mut();
    // SAFETY: getpwuid_r writes the record into entry, with string pointers into storage.
    // Copy the username while both allocations are still alive.
    unsafe {
        let status = libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            storage.as_mut_ptr().cast(),
            storage.len(),
            &mut result,
        );
        ensure!(
            status == 0 && !result.is_null(),
            "look up the current Unix account"
        );
        let name = entry.assume_init().pw_name;
        ensure!(!name.is_null(), "the current Unix account has no name");
        let name = CStr::from_ptr(name);
        ensure!(!name.is_empty(), "the current Unix account has no name");
        Ok(name.to_owned())
    }
}

struct Prompt<'a> {
    password: &'a Password,
    offered: bool,
}

// SAFETY: This is called only by Linux-PAM with the original Prompt supplied by authenticate.
// The Linux-PAM ABI passes an array of message pointers and requires an array allocated by
// malloc/calloc. Ownership of the replies transfers to PAM only on PAM_SUCCESS.
unsafe extern "C" fn converse(
    count: c_int,
    messages: *mut *const Message,
    replies: *mut *mut Response,
    data: *mut c_void,
) -> c_int {
    if !(1..=32).contains(&count) || messages.is_null() || replies.is_null() || data.is_null() {
        return PAM_CONV_ERR;
    }

    // SAFETY: Count and pointer shapes are checked above. PAM owns the messages, and the
    // Prompt remains exclusively accessible on this thread during the conversation.
    unsafe {
        *replies = ptr::null_mut();
        let prompt = &mut *data.cast::<Prompt<'_>>();
        let mut secret_index = None;
        for index in 0..count as usize {
            let message = *messages.add(index);
            if message.is_null() {
                return PAM_CONV_ERR;
            }
            match (*message).style {
                PAM_TEXT_INFO | PAM_ERROR_MSG => {}
                PAM_PROMPT_ECHO_OFF if secret_index.is_none() && !prompt.offered => {
                    secret_index = Some(index);
                }
                _ => return PAM_CONV_ERR,
            }
        }

        let response = libc::calloc(count as usize, size_of::<Response>()).cast::<Response>();
        if response.is_null() {
            return PAM_BUF_ERR;
        }

        if let Some(index) = secret_index {
            let length = prompt.password.len + 1;
            let secret = libc::malloc(length).cast::<u8>();
            if secret.is_null() {
                libc::free(response.cast());
                return PAM_BUF_ERR;
            }
            ptr::copy_nonoverlapping(prompt.password.bytes.as_ptr(), secret, length);
            (*response.add(index)).text = secret.cast();
            prompt.offered = true;
        }

        *replies = response;
        PAM_SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_whole_utf8_characters_and_clears_bytes() {
        let mut password = Password::default();
        assert!(password.push("xé"));
        password.pop();
        assert_eq!(password.len_chars(), 1);
        assert_eq!(&password.bytes[..4], b"x\0\0\0");
        password.clear();
        assert!(password.bytes.iter().all(|byte| *byte == 0));
        assert!(!password.push("a\0b"));
    }

    #[test]
    fn pam_denial_keeps_the_session_locked() -> Result<()> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("system-auth"),
            "auth required pam_deny.so\naccount required pam_permit.so\n",
        )?;
        let policy = Policy::fixture(directory.path())?;
        let mut password = Password::default();
        assert!(password.push("synthetic-password"));
        assert!(!policy.authenticate(password));
        Ok(())
    }

    #[test]
    fn pam_authentication_and_account_success_accept_the_password() -> Result<()> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("system-auth"),
            "auth required pam_permit.so\naccount required pam_permit.so\n",
        )?;
        let policy = Policy::fixture(directory.path())?;
        let mut password = Password::default();
        assert!(password.push("synthetic-password"));
        assert!(policy.authenticate(password));
        Ok(())
    }

    #[test]
    fn pam_account_denial_rejects_successful_authentication() -> Result<()> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("system-auth"),
            "auth required pam_permit.so\naccount required pam_deny.so\n",
        )?;
        let policy = Policy::fixture(directory.path())?;
        let mut password = Password::default();
        assert!(password.push("synthetic-password"));
        assert!(!policy.authenticate(password));
        Ok(())
    }
}
