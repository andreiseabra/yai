use std::collections::HashMap;

pub type Contas = HashMap<u32, u64>;

#[derive(Debug, PartialEq)]
pub enum Erro {
    Desconhecida,
    Saldo,
    Mesma,
}

pub fn transferir(contas: &mut Contas, de: u32, para: u32, valor: u64) -> Result<(), Erro> {
    if !contas.contains_key(&de) || !contas.contains_key(&para) {
        return Err(Erro::Desconhecida);
    }
    if de == para {
        return Err(Erro::Mesma);
    }
    let saldo = contas[&de].checked_sub(valor).ok_or(Erro::Saldo)?;
    contas.insert(de, saldo);
    *contas.entry(para).or_default() += valor;
    Ok(())
}
