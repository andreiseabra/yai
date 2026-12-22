import sys


def main(args):
    print(sum(int(a) for a in args))


if __name__ == "__main__":
    main(sys.argv[1:])
