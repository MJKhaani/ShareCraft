#!/usr/bin/env python3
"""Translate a v-prefixed release tag into native preview package versions."""
import argparse
import re


def versions(tag):
    match = re.fullmatch(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([a-z0-9]+(?:[.+-][a-z0-9]+)*))?", tag)
    if not match:
        raise ValueError("release tag must be vMAJOR.MINOR.PATCH[-prerelease]")
    major, minor, patch, pre = match.groups()
    bundle = ".".join((major, minor, patch))
    debian = bundle + ("~" + pre if pre else "")
    rpm_release = '0.' + re.sub(r'[^a-z0-9]+', '.', pre) if pre else '1'
    freebsd = bundle + (".a" + re.sub(r"[^a-z0-9]+", ".", pre) if pre else "")
    return bundle, debian, rpm_release, freebsd


def msix_version(tag):
    """Order alpha, beta, rc and stable sideload packages without collisions."""
    bundle = versions(tag)[0]
    if any(int(component) > 65535 for component in bundle.split(".")):
        raise ValueError("MSIX version components must be at most 65535")
    pre = tag.partition("-")[2]
    if not pre:
        revision = 65535
    else:
        match = re.fullmatch(r"(alpha|beta|rc)(?:\.(0|[1-9][0-9]*))?", pre)
        if not match:
            raise ValueError("MSIX tags must use alpha, beta, rc or their .N forms")
        stage, sequence = match.groups()
        sequence = int(sequence) + 1 if sequence is not None else 0
        if sequence > 16383:
            raise ValueError("MSIX prerelease sequence must be at most 16382")
        revision = {"alpha": 1, "beta": 16385, "rc": 32769}[stage] + sequence
    return f"{bundle}.{revision}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("format", choices=["bundle", "debian", "rpm-release", "freebsd", "msix"])
    parser.add_argument("tag")
    args = parser.parse_args()
    print(msix_version(args.tag) if args.format == "msix" else versions(args.tag)[["bundle", "debian", "rpm-release", "freebsd"].index(args.format)])
