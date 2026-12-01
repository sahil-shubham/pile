# Trademarks

pile's code is licensed under Apache-2.0 (`LICENSE`), and like any Apache-2.0 licence it grants no rights to the
names and marks that identify the official app (its section 6). Those stay Sahil Shubham's:

- the name **pile**, as the name of an app, service or product;
- the app icon and the cairn mark (`bundle/pile.icns`, `bundle/icon.swift` and the images made from them);
- the bundle identifiers `quest.pile` and every `quest.pile.*`;
- the pile.quest domain and the update feed served from it;
- the official Cloudflare OAuth client, whose id `.cargo/config.toml` sets as `PILE_CLOUDFLARE_CLIENT_ID`.

Building pile from this repo for yourself is fine as it is. If you distribute a build you changed, a fork:

- give it another name and its own icon, and don't present it as pile or as made by pile's author;
- change the bundle identifiers (`bundle/Info.plist`, `crates/pile-ios/ios/Info.plist`, `crates/pile-ios/ios/project.yml`)
  and the `pile://` URL scheme;
- register your own Cloudflare OAuth client and set its id as `PILE_CLOUDFLARE_CLIENT_ID` in `.cargo/config.toml`;
- don't point it at pile.quest's update feed, and change the OpenRouter `HTTP-Referer` and title pile sends
  (`crates/pile-agent/src/endpoint.rs`).

Saying that your fork is "based on pile" or "a fork of pile" is fine.
