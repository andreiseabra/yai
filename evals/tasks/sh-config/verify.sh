set -e
python3 -B -c 'import json,sys; sys.exit(json.load(open("config.json")) != {"nome": "api", "porta": 8080, "debug": False})'
