#!/usr/bin/env python3
"""Adds Spanish texts to sumi-i18n's table: python3 tools/es-add.py 'English=Español' ... (skips those already there)"""
import re, sys
p = 'shared/sumi-i18n/src/lib.rs'
s = open(p, encoding='utf-8').read()
have = set(re.findall(r'\(\s*"((?:[^"\\]|\\.)*)",', s))
esc = lambda x: x.replace('\\', '\\\\').replace('"', '\\"')
add = [a.split('=', 1) for a in sys.argv[1:]]
txt = ''.join(f'    ("{esc(a)}", "{esc(b)}"),\n' for a, b in add if a not in have)
s = s.replace('    // entity types\n', txt + '    // entity types\n', 1)
open(p, 'w', encoding='utf-8').write(s)
print(len([1 for a, _ in add if a not in have]), 'added')
