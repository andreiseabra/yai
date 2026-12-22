"""Funções de texto."""

import re
import unicodedata


def maiusculas(texto):
    return texto.upper()


def slug(titulo):
    plano = unicodedata.normalize("NFKD", titulo).encode("ascii", "ignore").decode()
    return re.sub(r"[^a-z0-9]+", "-", plano.lower()).strip("-")
