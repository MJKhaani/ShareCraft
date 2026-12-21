Name: sharecraft-desktop
%if 0%{?sharecraft_upgrade_fixture}
# Synthetic lower version for disposable package-manager upgrade tests only.
Version: 0.0.0
%else
Version: %{?sharecraft_version}%{!?sharecraft_version:0.1.0}
%endif
Release: %{?sharecraft_release}%{!?sharecraft_release:0.alpha.0}%{?dist}
Summary: Private local file and text sharing
License: LicenseRef-ShareCraft-Unfinalized
ExclusiveArch: x86_64
Source0: sharecraft-desktop
Source1: sharecraft.desktop
Source2: sharecraft.png

# Preserve the already-built Rust executable; RPM still scans its ELF dependencies.
%global debug_package %{nil}
%global __strip /bin/true
%description
Native ShareCraft desktop development preview.

%prep

%build

%install
install -D -m 0755 %{SOURCE0} %{buildroot}%{_bindir}/sharecraft-desktop
install -D -m 0644 %{SOURCE1} %{buildroot}%{_datadir}/applications/sharecraft.desktop
install -D -m 0644 %{SOURCE2} %{buildroot}%{_datadir}/pixmaps/sharecraft.png

%files
%{_bindir}/sharecraft-desktop
%{_datadir}/applications/sharecraft.desktop
%{_datadir}/pixmaps/sharecraft.png
