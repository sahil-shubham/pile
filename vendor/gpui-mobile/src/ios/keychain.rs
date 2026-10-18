//! Credentials in the iOS Keychain: one generic password per URL, with the URL as its service and
//! the username as its account. Items are readable once the phone has been unlocked after boot,
//! so foreground work right after a lock still finds them, and never leave this device (not in
//! backups restored elsewhere, not in iCloud Keychain).

use core_foundation::base::{CFType, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Limit, SearchResult};
use security_framework::passwords::delete_generic_password;
use security_framework_sys::access_control::kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
use security_framework_sys::base::{errSecDuplicateItem, errSecItemNotFound, errSecSuccess};
use security_framework_sys::item::{
    kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecValueData,
};
use security_framework_sys::keychain_item::{SecItemAdd, SecItemUpdate};
use std::ffi::c_void;

#[link(name = "Security", kind = "framework")]
extern "C" {
    static kSecAttrAccessible: CFStringRef;
}

/// Replaces whatever is kept for `url` with `username` and `password`. The new item is in place
/// (added, or the same account's updated) before any other account for `url` is removed, so a
/// failed write leaves what was kept.
pub(crate) fn write(url: &str, username: &str, password: &[u8]) -> Result<(), Error> {
    let key = |key: CFStringRef| unsafe { CFString::wrap_under_get_rule(key) };
    let query = [
        (key(unsafe { kSecClass }), key(unsafe { kSecClassGenericPassword }).into_CFType()),
        (key(unsafe { kSecAttrService }), CFString::new(url).into_CFType()),
        (key(unsafe { kSecAttrAccount }), CFString::new(username).into_CFType()),
    ];
    let values = [
        (key(unsafe { kSecValueData }), CFData::from_buffer(password).into_CFType()),
        (
            key(unsafe { kSecAttrAccessible }),
            key(unsafe { kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly }).into_CFType(),
        ),
    ];
    let add = CFDictionary::from_CFType_pairs(&[&query[..], &values[..]].concat());
    let status = unsafe { SecItemAdd(add.as_concrete_TypeRef(), std::ptr::null_mut()) };
    let status = if status == errSecDuplicateItem {
        // Updating the class too moves an item saved before it was pinned onto it.
        let query = CFDictionary::from_CFType_pairs(&query);
        let values = CFDictionary::from_CFType_pairs(&values);
        unsafe { SecItemUpdate(query.as_concrete_TypeRef(), values.as_concrete_TypeRef()) }
    } else {
        status
    };
    if status != errSecSuccess {
        return Err(Error::from_code(status));
    }
    for account in accounts(url)? {
        if account != username {
            match delete_generic_password(url, &account) {
                Err(error) if error.code() != errSecItemNotFound => return Err(error),
                _ => {}
            }
        }
    }
    Ok(())
}

/// The accounts of every item kept for `url`.
fn accounts(url: &str) -> Result<Vec<String>, Error> {
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(url)
        .load_attributes(true)
        .limit(Limit::All)
        .search();
    let results = match found {
        Ok(results) => results,
        Err(error) if error.code() == errSecItemNotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(results
        .into_iter()
        .filter_map(|result| match result {
            SearchResult::Dict(item) => Some(
                item.find(unsafe { kSecAttrAccount } as *const c_void)
                    .map(|value| unsafe { CFType::wrap_under_get_rule(*value) })
                    .and_then(|account| account.downcast::<CFString>())
                    .map(|account| account.to_string())
                    .unwrap_or_default(),
            ),
            _ => None,
        })
        .collect())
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
