The `pile` command is pile.app's own program. To type `pile` in a terminal, link it into a folder on your `PATH`:

```sh
ln -s /Applications/pile.app/Contents/MacOS/pile ~/.local/bin/pile
```

`pile path` opens a file or folder in the pile that's running, starting it if it isn't: `pile ideas.md:42` opens a file at line 42, `pile .` the folder you're in, and a bare `pile` brings pile to the front. The commands below run in the terminal and finish there. They use the pile the `PILE_DIR` environment variable names, or `~/Pile`.

Quit pile before `pile sync now`, or before `pile import` into the pile it has open: they write as this Mac, and nothing stops two programs writing the same history at once.
