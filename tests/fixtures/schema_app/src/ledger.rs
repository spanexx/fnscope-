pub struct LedgerEntry {
    pub id: String,
    pub amount: f64,
    memo: Option<String>,
}

pub fn read_ledger_entry(id: &str) -> LedgerEntry {
    LedgerEntry {
        id: id.to_owned(),
        amount: 0.0,
        memo: None,
    }
}
