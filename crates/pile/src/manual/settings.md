Settings (⌘,) is one page: Sync & backup, Agent, Shared (the pages you've shared), Editor (Vim keys), Pages (where your pile is) and Updates. What you change there applies at once.

What pile remembers between launches is in `.pile/settings.json` in your pile, apart from secrets such as keys, which are in the Keychain. pile reads most of the file when it opens, so a change made by hand applies the next time it does. These are all its keys:
