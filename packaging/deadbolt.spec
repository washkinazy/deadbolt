%global debug_package %{nil}

Name:           deadbolt
# x-release-please-start-version
Version:        0.1.3
# x-release-please-end
Release:        1%{?dist}
Summary:        PAM-authenticated Wayland session locker
License:        MIT
URL:            https://github.com/washkinazy/deadbolt
Source0:        https://github.com/washkinazy/deadbolt/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz

BuildRequires:  rust >= 1.89
BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  gtk4-layer-shell-devel
BuildRequires:  libxkbcommon-devel
BuildRequires:  pam-devel
Requires:       authselect-libs
Requires:       tzdata
Obsoletes:      visor < 1.2.2

%description
Deadbolt is a GTK 4 Wayland session locker with PAM authentication.

%prep
%autosetup

%build
# Fetch development dependencies before the offline package tests.
cargo fetch --locked
cargo build --workspace --release --locked --offline

%check
cargo test --workspace --release --locked --offline
test "$(target/release/%{name} --version)" = "%{name} %{version}"

%install
install -Dm755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dm644 config.example.toml %{buildroot}%{_datadir}/%{name}/config.example.toml
install -Dm644 themes/nord.toml %{buildroot}%{_datadir}/%{name}/themes/nord.toml

%files
%license LICENSE
%doc README.md CHANGELOG.md
%{_bindir}/%{name}
%dir %{_datadir}/%{name}
%{_datadir}/%{name}/config.example.toml
%dir %{_datadir}/%{name}/themes
%{_datadir}/%{name}/themes/nord.toml
