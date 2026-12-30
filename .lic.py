import os, re, glob
lock = open('Cargo.lock', encoding='utf-8').read()
pkgs = re.findall(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "([^"]+)"', lock)
base = r'D:/Code-E/Rust/.cargo/registry/src'
idx = {}
for root, dirs, files in os.walk(base):
    if 'Cargo.toml' in files and root.count(os.sep) - base.count(os.sep) == 1:
        n = os.path.basename(root)
        idx.setdefault(n.lower(), []).append(root)
out = {}
for name, ver in pkgs:
    cands = idx.get(name.lower(), [])
    hit = None
    for c in cands:
        if os.path.basename(c).endswith('-' + ver):
            hit = c
    if not hit:
        out.setdefault('UNKNOWN', []).append(name)
        continue
    txt = open(os.path.join(hit, 'Cargo.toml'), encoding='utf-8', errors='ignore').read()
    m = re.search(r'^license\s*=\s*"([^"]+)"', txt, re.M)
    lic = m.group(1) if m else 'none'
    out.setdefault(lic, []).append(name)
for k, v in sorted(out.items()):
    print(k, len(v), ' '.join(sorted(set(v))[:60]))
