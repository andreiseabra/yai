set -e
printf '2027-01-02 10:00:00 [WARN] a\nlixo [ERROR]\n2027-01-02 10:00:01 [ERROR] b\n2027-01-02 10:00:02 [INFO] c\n2027-01-02 10:00:03 [INFO] [WARN] d\n\n' > yai.log
[ "$(python3 -B analisar.py yai.log)" = "$(printf 'INFO 2\nERROR 1\nWARN 1')" ]
