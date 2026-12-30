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

    fn account_details(&self) -> Result<AccountDetails> {
        tactus_net::block_on(async {
            let (status, about, alerts) = tokio::join!(
                self.get("account/status", &[]),
                self.get("account/about", &[]),
                self.get("permission-alerts", &[])
            );
            Ok(parse::account_details(&status?, &about.unwrap_or_default(), &alerts.unwrap_or_default()))
        })
    }

    fn family_invite(&self, id: &str) -> Result<FamilyInvite> {
        let path = format!("account/family/invite-info/{}/", encode_component(id));
        Ok(parse::family_invite(&tactus_net::block_on(self.get(&path, &[]))?))
    }

    fn accept_family_invite(&self, id: &str) -> Result<()> {
        tactus_net::block_on(self.post(&format!("account/family/accept-invite/{}", encode_component(id)), &[]))?;
        Ok(())
    }
}
