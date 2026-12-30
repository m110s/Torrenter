#!/usr/bin/env python3
"""Builds ip-countries.bin (countries.rs) from DB-IP Lite, https://db-ip.com, CC BY 4.0.

    ./update-ip-countries.py              downloads this month's file
    ./update-ip-countries.py FILE.csv.gz  uses a downloaded one

Layout, all numbers big-endian: country count u8, that many two-letter codes, then for IPv4
and for IPv6: range count u32, the range starts, one country index per range. A range ends
where the next one starts. IPv4 starts are u32, IPv6 starts the upper 48 bits of the address.
"""
import csv, datetime, gzip, io, ipaddress, pathlib, sys, urllib.request

UNKNOWN = "ZZ"

if len(sys.argv) > 1:
    data = pathlib.Path(sys.argv[1]).read_bytes()
else:
    month = datetime.date.today().strftime("%Y-%m")
    with urllib.request.urlopen(f"https://download.db-ip.com/free/dbip-country-lite-{month}.csv.gz", timeout=60) as r:
        data = r.read()

ranges = {4: [], 6: []}
for start, end, country in csv.reader(io.TextIOWrapper(gzip.GzipFile(fileobj=io.BytesIO(data)), "ascii")):
    start, end = ipaddress.ip_address(start), ipaddress.ip_address(end)
    assert len(country) == 2 and country.isalpha() and country.isupper(), country
    ranges[start.version].append((int(start), int(end), country))


def starts(rows, drop_bits):
    """(start, country) wherever the country changes; only blocks of 2^drop_bits that one range fills"""
    points, covered = [], 0
    for start, end, country in sorted(rows):
        first = -(-start >> drop_bits)
        after = (end + 1) >> drop_bits
        if first >= after:
            continue
        if first > covered:
            points.append((covered, UNKNOWN))
        points.append((first, country))
        covered = after
    points.append((covered, UNKNOWN))
    merged = []
    for point in points:
        if not merged or merged[-1][1] != point[1]:
            merged.append(point)
    return merged


tables = [(starts(ranges[4], 0), 4), (starts(ranges[6], 80), 6)]
# The end of the address space does not fit, and nothing comes after it
tables = [([p for p in points if p[0] < 1 << 8 * width], width) for points, width in tables]
codes = sorted({country for points, _ in tables for _, country in points})
out = bytes([len(codes)]) + "".join(codes).encode()
for points, width in tables:
    out += len(points).to_bytes(4, "big")
    out += b"".join(start.to_bytes(width, "big") for start, _ in points)
    out += bytes(codes.index(country) for _, country in points)
target = pathlib.Path(__file__).with_name("ip-countries.bin")
target.write_bytes(out)
print(f"{target}: {len(codes)} countries, {len(tables[0][0])} + {len(tables[1][0])} ranges, {len(out) // 1024} KB")
