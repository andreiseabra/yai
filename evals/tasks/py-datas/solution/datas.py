from datetime import datetime, timedelta


def dias_uteis(inicio, fim):
    a, b = (datetime.strptime(x, "%d/%m/%Y") for x in (inicio, fim))
    return sum((a + timedelta(i)).weekday() < 5 for i in range((b - a).days + 1))
