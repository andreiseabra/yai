Entre o load e o store outra thread pode escrever. Use fetch_add, que faz as duas coisas de forma atômica.
