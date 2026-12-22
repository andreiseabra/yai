set -e
python3 -B -c 'import json,sys; sys.exit(json.load(open("resumo.json")) != {"Ana": 35, "Beto": 14, "Caio": 0})'
