import re, pathlib
source=pathlib.Path('../src/config.rs').read_text()
themes=re.findall(r'ThemePalette \{\s*name: "([^"]+)"(.*?)\n            \},',source,re.S)
assert len(themes)==6
with open('Sources/Palettes.swift','w') as f:
 print('// Generated from Kuro src/config.rs by palettes.py\nlet palettes = [',file=f)
 for name,body in themes:
  colors=re.findall(r'"#([0-9a-fA-F]{6})"',body)
  assert len(colors)==26
  print('    Theme("'+name+'", ['+', '.join('0x'+c for c in colors)+']),',file=f)
 print(']',file=f)
