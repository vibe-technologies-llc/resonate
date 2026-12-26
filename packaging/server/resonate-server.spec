Name:           resonate-server
Version:        0.26.1
Release:        1%{?dist}
Summary:        Sync server for Resonate: keeps sealed records and introduces devices
License:        AGPL-3.0-or-later
Source0:        resonate-%{version}.tar.gz
ExclusiveArch:  x86_64

%global rust_baseline x86-64-v3
%global debug_package %{nil}

BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  rust
BuildRequires:  systemd-rpm-macros
%{?systemd_requires}

%description
The Resonate sync server keeps records its devices sealed under keys it never
holds, and introduces devices that share a pairing code. It runs as a
hardened systemd service with a dynamic user.

%prep
%autosetup -n resonate-%{version}

%build
export RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=%{rust_baseline} -C debuginfo=0"
cargo build --locked --release --package resonate-server

%install
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/resonate-server" %{buildroot}%{_bindir}/resonate-server
install -Dm644 packaging/server/resonate-server.service %{buildroot}%{_unitdir}/resonate-server.service
install -Dm644 packaging/server/resonate-server.env %{buildroot}%{_sysconfdir}/resonate-server/resonate-server.env
install -Dm755 packaging/server/hand-over-credentials.sh %{buildroot}%{_prefix}/lib/resonate-server/hand-over-credentials

%post
%systemd_post resonate-server.service

%preun
%systemd_preun resonate-server.service

%postun
%systemd_postun_with_restart resonate-server.service

%files
%license LICENSE
%doc README.md COPYRIGHT
%{_bindir}/resonate-server
%{_unitdir}/resonate-server.service
%{_prefix}/lib/resonate-server/
%dir %{_sysconfdir}/resonate-server
%config(noreplace) %{_sysconfdir}/resonate-server/resonate-server.env

%changelog
* Sat Dec 26 2026 Resonate - 0.26.1-1
- Patch release with the Fedora packages and the iPhone library header
* Sat Dec 26 2026 Resonate - 0.26.0-1
- Features; see the GitHub release for the list
* Thu Dec 24 2026 Resonate - 0.25.0-1
- Features; see the GitHub release for the list
* Sun Dec 20 2026 Resonate - 0.24.0-1
- Features; see the GitHub release for the list
* Thu Dec 17 2026 Resonate - 0.23.0-1
- Features; see the GitHub release for the list
* Thu Dec 10 2026 Resonate - 0.22.0-1
- Features; see the GitHub release for the list
* Sun Dec 06 2026 Resonate - 0.21.0-1
- Features; see the GitHub release for the list
* Sun Dec 06 2026 Resonate - 0.20.0-1
- Features; see the GitHub release for the list
* Thu Dec 03 2026 Resonate - 0.19.0-1
- Features; see the GitHub release for the list
* Wed Dec 02 2026 Resonate - 0.18.0-1
- Features; see the GitHub release for the list
* Tue Nov 24 2026 Resonate - 0.17.0-1
- Features; see the GitHub release for the list
* Sat Nov 21 2026 Resonate - 0.16.0-1
- Features; see the GitHub release for the list
* Fri Nov 20 2026 Resonate - 0.15.0-1
- Features; see the GitHub release for the list
* Thu Nov 19 2026 Resonate - 0.14.0-1
- Features; see the GitHub release for the list
* Tue Nov 17 2026 Resonate - 0.13.0-1
- Features; see the GitHub release for the list
* Tue Nov 17 2026 Resonate - 0.12.0-1
- Features; see the GitHub release for the list
* Sat Nov 14 2026 Resonate - 0.11.0-1
- Features; see the GitHub release for the list
* Fri Nov 13 2026 Resonate - 0.10.0-1
- Features; see the GitHub release for the list
* Thu Nov 12 2026 Resonate - 0.9.0-1
- Features; see the GitHub release for the list
* Tue Nov 10 2026 Resonate - 0.8.0-1
- Features; see the GitHub release for the list
* Mon Nov 09 2026 Resonate - 0.7.0-1
- Features; see the GitHub release for the list
* Sat Nov 07 2026 Resonate - 0.6.0-1
- Features; see the GitHub release for the list
* Thu Nov 05 2026 Resonate - 0.5.0-1
- Features; see the GitHub release for the list
* Sun Nov 01 2026 Resonate - 0.4.0-1
- Features; see the GitHub release for the list
* Fri Oct 30 2026 Resonate - 0.3.0-1
- Features; see the GitHub release for the list
* Tue Oct 27 2026 Resonate - 0.2.0-1
- Features; see the GitHub release for the list
* Sun Oct 25 2026 Resonate - 0.1.1-1
- Fixes only; see the GitHub release for the list
* Tue Oct 20 2026 Resonate - 0.1.0-1
- Add Fedora RPM packaging for the sync server
