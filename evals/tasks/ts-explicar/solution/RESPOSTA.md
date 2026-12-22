O cache só é preenchido depois do await, então chamadas simultâneas não o encontram. Guarde a promise no cache antes de aguardar.
