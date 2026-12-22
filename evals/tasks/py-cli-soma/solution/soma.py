import sys


def main(args):
    media = "--media" in args
    numeros = [int(a) for a in args if a != "--media"]
    print(f"{sum(numeros) / len(numeros):.2f}" if media else sum(numeros))


if __name__ == "__main__":
    main(sys.argv[1:])
