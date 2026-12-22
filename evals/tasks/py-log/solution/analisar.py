import collections
import re
import sys

linha = re.compile(r"^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d \[(\w+)\] ")
with open(sys.argv[1]) as f:
    conta = collections.Counter(m.group(1) for m in map(linha.match, f) if m)
for nivel, n in sorted(conta.items(), key=lambda x: (-x[1], x[0])):
    print(nivel, n)
