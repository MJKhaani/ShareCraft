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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("format", choices=["bundle", "debian", "rpm-release", "freebsd"])
    parser.add_argument("tag")
    args = parser.parse_args()
    print(versions(args.tag)[["bundle", "debian", "rpm-release", "freebsd"].index(args.format)])
