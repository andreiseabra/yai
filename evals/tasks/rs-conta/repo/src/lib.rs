use std::collections::HashMap;

pub type Contas = HashMap<u32, u64>;

#[derive(Debug, PartialEq)]
pub enum Erro {
    Desconhecida,
    Saldo,
    Mesma,
}
