use super::*;

impl AccountService for YandexService {
    fn account(&self) -> Result<Account> {
        tactus_net::block_on(self.fetch_account())
    }

    fn account_settings(&self) -> Result<AccountSettings> {
        Ok(parse::account_settings(&tactus_net::block_on(self.get("account/settings", &[]))?))
    }

    fn set_account_option(&self, option: AccountOption, enabled: bool) -> Result<()> {
        tactus_net::block_on(self.post("account/settings", &[(option.key(), option.encode(enabled))]))?;
        Ok(())
    }

    fn consume_promo_code(&self, code: &str) -> Result<String> {
        let value = tactus_net::block_on(
            self.post("account/consume-promo-code", &[("code", code), ("language", tactus_net::language())]),
        )?;
        Ok(parse::promo_status(&value))
    }
}
