//! Credentials in the iOS Keychain: one generic password per URL, with the URL as its service and
//! the username as its account.

use core_foundation::base::{CFType, TCFType};
use core_foundation::data::CFData;
use core_foundation::string::CFString;
use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
use security_framework::passwords::set_generic_password;
use security_framework_sys::base::errSecItemNotFound;
use security_framework_sys::item::{kSecAttrAccount, kSecValueData};
use std::ffi::c_void;

/// Replaces whatever is kept for `url` with `username` and `password`.
pub(crate) fn write(url: &str, username: &str, password: &[u8]) -> Result<(), Error> {
    delete(url)?;
    set_generic_password(url, username, password)
}

/// The username and password kept for `url`, or `None` if there are none.
pub(crate) fn read(url: &str) -> Result<Option<(String, Vec<u8>)>, Error> {
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(url)
        .load_attributes(true)
        .load_data(true)
        .limit(1)
        .search();
    let results = match found {
        Ok(results) => results,
        Err(error) if error.code() == errSecItemNotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let Some(SearchResult::Dict(item)) = results.into_iter().next() else {
        return Ok(None);
    };
    let value = |key: *const c_void| {
        item.find(key)
            .map(|value| unsafe { CFType::wrap_under_get_rule(*value) })
    };
    let (account, data) = unsafe {
        (
            value(kSecAttrAccount as *const c_void),
            value(kSecValueData as *const c_void),
        )
    };
    let Some(password) = data.and_then(|data| data.downcast::<CFData>()) else {
        return Ok(None);
    };
    // An item saved without an account has no account attribute.
    let username = account
        .and_then(|account| account.downcast::<CFString>())
        .map(|account| account.to_string())
        .unwrap_or_default();
    Ok(Some((username, password.bytes().to_vec())))
}

/// Forgets whatever is kept for `url`; nothing kept is not an error.
pub(crate) fn delete(url: &str) -> Result<(), Error> {
    match ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(url)
        .delete()
    {
        Err(error) if error.code() == errSecItemNotFound => Ok(()),
        result => result,
    }
}
