set -e
[ "$(python3 -B soma.py 1 2 3)" = "6" ]
[ "$(python3 -B soma.py --media 1 2 4)" = "2.33" ]
[ "$(python3 -B soma.py 5 6 --media)" = "5.50" ]
