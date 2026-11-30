#!/usr/bin/env python3
"""Adds to sumi-i18n's Spanish table the texts the app uses (t("..."), tf("..."), and the tables' literals) that
sumi-designer's Gambas catalog (../sumi-designer/.lang/es.po) already translates, so both programs say the same.
Lists what is still missing. Run from the repository: python3 tools/es-from-gambas.py"""
import glob, os, re, sys

po_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '../../sumi-designer/.lang/es.po')
po = open(po_path, encoding='utf-8').read()
join = lambda s: ''.join(re.findall(r'"((?:[^"\\]|\\.)*)"', s))
tr = {}
for m in re.finditer(r'msgid ((?:"(?:[^"\\]|\\.)*"\n)+)msgstr ((?:"(?:[^"\\]|\\.)*"\n?)+)', po):
    if join(m.group(2)):
        tr[join(m.group(1))] = join(m.group(2))
src = ''.join(open(f, encoding='utf-8').read() for f in glob.glob('sumi-designer/sumi-app/src/*.rs'))
used = set(re.findall(r'\bt\("((?:[^"\\]|\\.)*)"\)', src)) | set(re.findall(r'\btf\("((?:[^"\\]|\\.)*)"', src))
# literals in tables (headers, tooltips, property names) that Gambas translates
used |= {s for s in re.findall(r'"((?:[^"\\]|\\.){2,})"', src) if s in tr}
lib_path = 'shared/sumi-i18n/src/lib.rs'
lib = open(lib_path, encoding='utf-8').read()
have = set(re.findall(r'\(\s*"((?:[^"\\]|\\.)*)",', lib))
# Gambas' placeholders are &1, &2...; ours {0}, {1}...
to_gb = lambda u: re.sub(r'\{(\d)\}', lambda m: '&' + str(int(m.group(1)) + 1), u)
to_rs = lambda u: re.sub(r'&(\d)', lambda m: '{' + str(int(m.group(1)) - 1) + '}', u)
for u in list(used):
    if u not in tr and to_gb(u) in tr:
        tr[u] = to_rs(tr[to_gb(u)])
add = [(u, tr[u]) for u in sorted(used) if u and u not in have and u in tr]
if add:
    lib = lib.replace('    // entity types\n', ''.join(f'    ("{a}", "{b}"),\n' for a, b in add) + '    // entity types\n', 1)
    open(lib_path, 'w', encoding='utf-8').write(lib)
print(f'{len(add)} added')
missing = [u for u in sorted(used) if u and u not in have and u not in tr and re.search('[a-z]', u) and ' ' in u]
print('not in es.po:', *missing, sep='\n  ')
