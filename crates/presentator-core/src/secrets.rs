/// Платформенная защита сохранённых credentials. Реализация обязана возвращать
/// ошибку на неподдерживаемой ОС и не должна заменять защищённый blob plaintext.
pub trait SecretProtector: Send + Sync {
    fn protect(&self, secret: &str) -> Result<String, String>;
    fn unprotect(&self, blob: &str) -> Result<String, String>;
}
