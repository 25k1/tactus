use super::*;

impl AccountService for YandexService {
    fn account(&self) -> Result<Account> {
        net::block_on(self.fetch_account())
    }

    fn account_settings(&self) -> Result<AccountSettings> {
        Ok(parse::account_settings(&net::block_on(self.get("account/settings", &[]))?))
    }

    fn set_account_option(&self, option: AccountOption, enabled: bool) -> Result<()> {
        net::block_on(self.post("account/settings", &[(option.key(), option.encode(enabled))]))?;
        Ok(())
    }

    fn consume_promo_code(&self, code: &str) -> Result<String> {
        let value =
            net::block_on(self.post("account/consume-promo-code", &[("code", code), ("language", net::language())]))?;
        Ok(parse::promo_status(&value))
    }
}
