#!/usr/bin/env python3
import os
import sys
import argparse
from collections import defaultdict


def is_hidden(name: str) -> bool:
    return name.startswith('.')


def walk_sizes(root, show_hidden=False, one_file_system=False, follow_links=False):
    root = os.path.realpath(root)
    try:
        root_dev = os.stat(root).st_dev
    except FileNotFoundError:
        raise SystemExit(f"Root not found: {root}")

    file_sizes = {}
    dir_children = defaultdict(list)
    dir_sizes = defaultdict(lambda: [0, 0])  # path -> [bytes, files]
    visited_inodes = set()  # (st_dev, st_ino)

    for cur, dirs, files in os.walk(root, followlinks=follow_links):
        # Apply filters to dirs in-place to prune traversal
        pruned_dirs = []
        for d in dirs:
            if not show_hidden and is_hidden(d):
                continue
            full = os.path.join(cur, d)
            try:
                st = os.lstat(full) if not follow_links else os.stat(full)
            except FileNotFoundError:
                continue
            if one_file_system and st.st_dev != root_dev:
                continue
            pruned_dirs.append(d)
            dir_children[cur].append(full)
            dir_sizes[full]  # seed
        dirs[:] = pruned_dirs

        # Files
        for f in files:
            if not show_hidden and is_hidden(f):
                continue
            full = os.path.join(cur, f)
            try:
                st = os.lstat(full) if not follow_links else os.stat(full)
            except FileNotFoundError:
                continue
            # Skip symlinks (match Rust code default when not following)
            if not follow_links and os.path.islink(full):
                continue
            if one_file_system and st.st_dev != root_dev:
                continue
            # Avoid double counting hardlinks
            key = (st.st_dev, st.st_ino)
            if key in visited_inodes:
                continue
            visited_inodes.add(key)

            size = st.st_size
            file_sizes[full] = size
            dir_children[cur].append(full)

    # Seed root
    dir_sizes[root]

    # Aggregate direct file sizes into immediate parent dir
    for fp, sz in file_sizes.items():
        parent = os.path.dirname(fp)
        dir_sizes[parent][0] += sz
        dir_sizes[parent][1] += 1

    # Propagate upwards by depth (post-order)
    all_dirs = list(dir_sizes.keys())
    all_dirs.sort(key=lambda p: -len(os.path.realpath(p).split(os.sep)))
    for d in all_dirs:
        if d == root:
            continue
        parent = os.path.dirname(d)
        if parent:
            size, files = dir_sizes[d]
            dir_sizes[parent][0] += size
            dir_sizes[parent][1] += files

    return root, dir_sizes, file_sizes, dir_children


def human(n):
    # Simple IEC format
    units = ['B','KiB','MiB','GiB','TiB']
    i = 0
    x = float(n)
    while x >= 1024 and i < len(units)-1:
        x /= 1024.0
        i += 1
    if i == 0:
        return f"{int(n)} {units[i]}"
    return f"{x:.1f} {units[i]}"


def main():
    ap = argparse.ArgumentParser(description="Verify directory size aggregation in bytes")
    ap.add_argument('path', nargs='?', default='.', help='root path (default: .)')
    ap.add_argument('--show-hidden', action='store_true')
    ap.add_argument('--one-file-system', action='store_true')
    ap.add_argument('--follow-links', action='store_true')
    ap.add_argument('--top', type=int, default=15, help='show top N children of root')
    args = ap.parse_args()

    root, dir_sizes, file_sizes, children = walk_sizes(
        args.path,
        show_hidden=args.show_hidden,
        one_file_system=args.one_file_system,
        follow_links=args.follow_links,
    )

    total_bytes, total_files = dir_sizes[root]
    print(f"Root: {root}")
    print(f"Total size (bytes): {total_bytes} ({human(total_bytes)})")
    print(f"Total files: {total_files}")
    print()
    print(f"Top {args.top} children of root by size:")
    kids = children.get(root, [])
    kid_sizes = []
    for k in kids:
        if k in file_sizes:
            sz = file_sizes[k]
        else:
            sz = dir_sizes.get(k, (0,0))[0]
        kid_sizes.append((k, sz))
    kid_sizes.sort(key=lambda t: (-t[1], t[0]))
    for k, sz in kid_sizes[:args.top]:
        print(f"  {human(sz):>10}  {k}")

    # Optional: compare with 'du -sb' if available
    try:
        import subprocess
        out = subprocess.check_output(['du', '-sb', root], text=True).strip().split('\t')[0]
        du_bytes = int(out)
        print("\nReference (du -sb):", du_bytes, f"({human(du_bytes)})")
        if du_bytes != total_bytes:
            print("Note: du counts disk blocks; this script sums file byte sizes.")
    except Exception:
        pass


if __name__ == '__main__':
    main()

