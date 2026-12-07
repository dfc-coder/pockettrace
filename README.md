# PocketTrace

![Trace, span, and snapshot cards tucked into a pocket](assets/pockettrace-banner.webp)

**See what happened inside a program run, step by step, on your own computer.**

When a program fails (a script, an app, an AI agent), PocketTrace shows each step it
took, how long it took and where it went wrong. Everything stays on your computer.
The screen calls each recorded run a *trace*.

> Beta for **Windows and Linux (64-bit)**. macOS is not supported yet.

## Try it in 5 minutes

**1. Download.** Open the [Releases page](https://github.com/dfc-coder/pockettrace/releases),
take the top entry and, under *Assets*, download one file:

- Windows: the one ending in `-windows-x86_64.zip`
- Linux: the one ending in `-linux-x86_64.tar.gz`

**2. Unpack it and open a terminal inside the folder.** The terminal is a window where
you type commands.

- Windows: right-click the zip, choose *Extract All*. Keep it inside your own user
  folder (for example Documents), not a shared one. Open the new folder, click its
  address bar, type `powershell` and press Enter. A window with a line of text opens.
- Linux: open the Terminal app and run
  `cd ~/Downloads && tar -xzf pockettrace-*-linux-x86_64.tar.gz && cd pockettrace-*-linux-x86_64`

**3. Load the example and start PocketTrace.** Type the two lines one at a time, in order.

Windows:

```
.\pockettrace.exe ingest traces.json
.\pockettrace.exe serve
```

Linux:

```
./pockettrace ingest traces.json
./pockettrace serve
```

The first line ends with `ingested snapshot from traces.json`. The second prints a
few lines (including `local url: http://127.0.0.1:4319`) and then seems to hang. That is
normal: PocketTrace is running. Leave the window open.

**4. Open it.** Type <http://127.0.0.1:4319> in your browser's address bar (it only works
while PocketTrace is running). You will see three example runs. Type `permission` in the
search box and press Enter, then open the one marked `failed` (named
`backend.write-user-cache`) and click the step `open_file` to see what went wrong.
If the page does not load, see [troubleshooting](docs/TROUBLESHOOTING.md).

**5. Stop it** with `Ctrl+C` in the terminal window, or just close the window. Your data
is kept. To come back later, open a terminal in the same folder (step 2) and run only the
`serve` line.

## Use it with your own program

This is for developers. The SDKs (Python, TypeScript, Go and Rust) come from the source
code on GitHub, not from the download above. Your program records its steps and calls
`send()`; while PocketTrace is running, the run appears in the browser. Setup:
[sdk/README.md](sdk/README.md).

## Other commands

While `serve` is running, open a second terminal in the same folder (repeat step 2), or
press `Ctrl+C` first. On Windows use `.\pockettrace.exe` instead of `./pockettrace`.

```sh
./pockettrace list                                     # all stored runs
./pockettrace search permission                        # runs containing a word
./pockettrace export trace_backend_write > report.md   # a report to share
./pockettrace delete trace_backend_write               # remove one run (cannot be undone)
./pockettrace delete --all                             # remove everything (cannot be undone)
```

## Your data (persistence)

- Runs are saved in a `.pockettrace` folder, inside the folder where you start
  PocketTrace. Start it from the same place to see the same runs.
- There is no password. Use it only on a computer that you alone use, and do not expose it
  to other computers or the internet. It only accepts connections from your own computer.
- PocketTrace does not hide secrets: the browser and the stored data show everything the
  program recorded. The exported report hides only some obvious ones, so read
  [safe sharing](docs/SAFE_SHARING.md) before sending a report to anyone. Try it with
  made-up data first.
- On Linux, if PocketTrace says the data folder is accessible by others, run
  `chmod 700 .pockettrace && chmod 600 .pockettrace/pockettrace.db`.

## Something not working?

- [Troubleshooting](docs/TROUBLESHOOTING.md): errors, port already in use, empty list.
- Questions or bugs: [open an issue](https://github.com/dfc-coder/pockettrace/issues/new)
  with your version (`./pockettrace --version`, or `.\pockettrace.exe --version` on
  Windows), your system and what you tried. Do not attach real data.
- Security problems: report them privately through
  [GitHub](https://github.com/dfc-coder/pockettrace/security/advisories/new).

## More

[Checking the download](docs/BETA.md) · [Build from source](docs/GETTING_STARTED.md) ·
[Technical reference](docs/REFERENCE.md) · [Data format](docs/CONTRACTS.md) ·
[Security review](docs/SECURITY-REVIEW.md)

PocketTrace is licensed under the [MIT License](LICENSE). Third-party dependencies
retain their own licenses.
