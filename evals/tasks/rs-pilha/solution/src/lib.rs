#[derive(Default)]
pub struct Pilha {
    itens: Vec<i32>,
}

impl Pilha {
    pub fn empilhar(&mut self, item: i32) {
        self.itens.push(item);
    }

    pub fn desempilhar(&mut self) -> Option<i32> {
        self.itens.pop()
    }

    pub fn topo(&self) -> Option<i32> {
        self.itens.last().copied()
    }

    pub fn tamanho(&self) -> usize {
        self.itens.len()
    }
}
