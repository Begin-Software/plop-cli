# plop

Put a file on the web.

```
plop upload index.html
# https://you.plop.so/a8xk2m9f0p
```

Give it a name:

```
plop upload index.html ccar.se/games
# https://you.plop.so/a8xk2m9f0p
# https://ccar.se/games
```

Update either one by uploading to its URL again. The URL stays the same:

```
plop upload index.html https://you.plop.so/a8xk2m9f0p
```

Every version is kept at its own random URL. Find them in your [files list](https://plop.so/plops). Nobody can get to an old version from the plop's URL.

## Install

```
brew install begin-software/tap/plop
```

## Commands

```
plop login                        # authenticate via browser
plop upload <file> [alias]        # upload a file, or update the plop at that alias
plop delete <id>                  # delete a plop and all its versions, or one version by its ID
plop claim <username>             # claim username.plop.so
plop domains list                 # list your domains and any DNS they need
plop domains add <hostname>       # add a custom domain ($5/month), or recheck one
plop domains default <hostname>   # use this domain in the links of new plops
plop domains remove <hostname>    # remove a custom domain and end its subscription
```

Claim a username before your first upload. It has to be 3 to 30 characters, and you can't change it later. Custom domains are in private beta.

## Built for agents

plop is designed to be called by AI coding agents. Upload build artifacts, screenshots, reports — anything your agent needs to share.

```python
import subprocess
result = subprocess.run(["plop", "upload", "report.html", "ccar.se/report"], capture_output=True, text=True)
print(result.stdout)
# https://you.plop.so/a8xk2m9f0p
# https://ccar.se/report
```

## Requirements

`curl`, which macOS and Windows 10 or later already have. To build from source, install [Rust](https://rustup.rs) and run `cargo build --release`. There are no other dependencies.
