# Mechanics sheet — core features of the original terminal program

Target: MobaXterm.exe (PE x86, Delphi), sha256 47d5c232…af8af. Read with Craft Anything (Ghidra Deep mode + form data in `.rsrc`).
Everything below is written in my own words; the rebuild's code is written from this sheet.

## Session storage (saved sessions)
| Rule | Value | Source |
|---|---|---|
| Sessions are saved in an INI file, one section per folder | `[Bookmarks]` for the root, `[Bookmarks_1]`, `[Bookmarks_2]`… for folders | FUN_008e04b0 (SaveBookmarksToIni, method table at 0x8dee8e), FUN_008e0290 |
| Each section has a folder path key | `SubRep=<folder path>` (empty for root) | FUN_008e0290 |
| Each section has an icon number key | `ImgNum=<n>` | FUN_008e0290 |
| Each session is one line in its folder's section | `<session name>=<encoded settings>` | FUN_008e0290 |
| Folder paths nest | `SubRep=<level>\<level>`: a nested folder's path joins its levels with a backslash, e.g. `SubRep=Work\Prod` | live MobaXterm.ini sessions file, section `[Bookmarks_3]` with `SubRep=2.<name>\SBC_CB` (evidence ev_3e06ee09aef71caa58648eb8e8fb3a0e2620c32f622218e727a25e1b0fc063cd) |
| An empty folder keeps its section | a folder with no sessions is still a `[Bookmarks_N]` section with `SubRep` and `ImgNum=41`, and no entry lines | live MobaXterm.ini sessions file, section `[Bookmarks_7]` has no entries (evidence ev_3e06ee09aef71caa58648eb8e8fb3a0e2620c32f622218e727a25e1b0fc063cd) |
| SSH session line starts with | `" #109#0%"` then `host%port%user%…` | sub_9939dc (strings at 0x993f44–0x993f88) |
| Telnet / rlogin codes | `" #98#1%"`, `" #100#2%"` | strings at 0x993ff0–0x99402c |
| `;` inside values is escaped as | `__PTVIRG__` | string at 0x993f2c next to sub_9939dc |
| Saving first deletes `Bookmarks`, `Bookmarks_1`… until one is missing, then rewrites the tree | loop | FUN_008e04b0 |

Rebuild: same layout in its own `sessions.ini`. Local-shell sessions use an own code `" #shell#0%"` (estimated: the original's local-shell code was not read), and serial sessions `" #serial#0%"` (own code, see "Added while building"). `%` inside values is escaped as `__PCT__` (own choice).

## SSH session form ("Basic SSH settings")
| Field | Value | Source |
|---|---|---|
| Remote host | required (`Remote host *`) | form data at 0x1451c00 |
| Specify username | checkbox + text; blank = your Windows user name | form data at 0x1451c00 (hint text) |
| Port | default 22, min 1, max 65535 | form data at 0x14520b0 (`Value 0x16`, `MaxValue 0xFFFF`, `MinValue 1`) |

## Terminal
| Setting | Value | Source |
|---|---|---|
| Scrollback lines | 360000 (min 60, max 360000000) | form data at 0x14010c0 |
| Font size | 10 pt (min 6, max 120) | form data at 0x144df40 (`SpinFontSize`) |
| Terminal type | `xterm-256color` | form data at 0x1400e40 |
| Backspace sends ^H | off by default → Backspace sends DEL (0x7F) | option at 0x14225be; default estimated |
| Paste using right-click | option exists (Ctrl/Shift+right-click still opens the menu) | form data at 0x1422e40; default on is estimated |
| Engine | PuTTY engine → PuTTY's 16-colour palette | changelog at 0xc50a60; palette values estimated |
| When the connection ends | red "Session stopped", then "Press <return> to exit tab", "Press r to restart session" | strings at 0x989080 |
| Tab menu | Rename tab, Duplicate tab, Close tab, Close all tabs to the left/right, Close all tabs | strings at 0x146a45d–0x146a744 |
| Font size menu | Increase / Decrease the terminal font size | strings at 0x14650fc, 0x1465210 |
| Font face | The default font name is `MobaFont`, a font file the original ships (based on Bitstream Vera Sans Mono). The name is kept in the INI under the key `Font2` and the size under `FontHeight2` (default 10). | function 0x8f125c (settings loader); key `Font2` at 0x8f3f58 with the default at 0x8f3f44; key `FontHeight2` at 0x8f4030 (evidence ev_95602c91ea1e7a4440675553ac4dffca18cd0b21edb595ecbe1fdd33b02ab1a4, ev_e5087f2201418d496352210c2b56938893a3dfb4a332022996d8bdada9f333e0, ev_cc3076f089209052642807cb60fd07e84b8af5a24d5d8ba9d199d4d25bcc9a73) |
| Font face in the rebuild | The rebuild draws the terminal with **D2Coding** (Ver 1.3.2, 2018-05-24, NAVER), the font the person asked for. The font file `D2Coding-Ver1.3.2-20180524-all.ttc` is bundled in `assets/fonts/` and embedded in the program, so it works on a PC where the font is not installed. It is a true monospace font: all 95 printable ASCII characters are one cell wide (500/1000 em) and all 11,172 Hangul syllables are exactly two cells wide (1000/1000 em), so the grid stays aligned with Korean text. The name is still stored under the original's key `Font2` and the size under `FontHeight2`. | own choice, requested by the person; font file SHA-256 `3722c0295b77510e969003241e12cdbffe27e30e80f3c73137439d18e23b9bdb`, 8,454,044 bytes (evidence ev_efa896f0cd07e068a6fdd6af21645fbc300e5ca9b18e5270e81a56b096a2239b) |
| Font face in the rebuild (the original's own font) | The original's `MobaFont` file cannot be copied, so it is only named in the settings window as the original's font. It is not drawn. | own choice, from the font keys above |
| Terminal cell width | One cell is 0.5 em wide: `head.unitsPerEm` is 1000 and every printable ASCII character has an `hmtx` advance of 500. Every Hangul syllable has an advance of 1000, so it takes exactly two cells (all 11,172 syllables from U+AC00 to U+D7A3). The box-drawing block U+2500..U+257F is complete (128 glyphs). | measured from the bundled font file `assets/fonts/D2Coding-Ver1.3.2-20180524-all.ttc` (evidence ev_efa896f0cd07e068a6fdd6af21645fbc300e5ca9b18e5270e81a56b096a2239b) |

## Window layout (from capture/window.png, 1348×882 with title bar)
| Part | Value | Source |
|---|---|---|
| Main background | #141414 | pixel samples |
| Terminal background | #1e1e1e, which is the original's default `BackgroundColour` 30,30,30 | pixel samples and function 0x8bc8f0 (colour table), evidence ev_0fca187014bd32cd4d5c3d8ab7566849d59c861f4d69d962781b8053bc5df5f8 |
| Sidebar header / dividers | #323232 | pixel samples |
| Active sidebar tab marker | #ff8300 | pixel samples |
| Toolbar | icons with labels: Session, Servers, Tools, Sessions, View, Split, MultiExec, Tunneling, Packages, Settings, Help · right: X server, Exit | `.rsrc` strings at 0x1429668–0x1429a7f |
| Sidebar | ≈290 px wide; vertical tab strip ≈36 px; Quick connect box on top | screenshot |
| File list | columns "Name" and "Size (KB)", "Follow terminal folder" checkbox at the bottom | screenshot, string at 0x1463b42 |

## What the rebuild leaves out (asked/decided)
X server, RDP/VNC/FTP session types, tunnels, packages, games, remote monitoring bar. SSH terminals run this computer's OpenSSH client inside the tab; the file browser uses a built-in SSH library with key, agent or password login.

There is only one address book. An SSH entry opens both the terminal and that server's file browser: the toolbar "Files" button and the address book context menu ("Open file browser") act on the SSH entry of the open tab. No separate file-transfer entry type exists — the original's session-type table has no SFTP code either. Old file-transfer lines (`" #sftp#0%"`) in an existing sessions file are read as SSH entries.

## Search in the terminal, multi-execution, logging and paste delay
| Rule | Value | Source |
|---|---|---|
| The original can search inside the terminal | a "Find in terminal" item exists in its menus | strings at 0x146b4ed; help text (evidence ev_9741167dba7aa086b48c0e62a3d585366b301bf4c27e0e43ee648d251790926a, ev_62159125b161bb81cdb9ad12b870846bc1386c96d4209c73630489403e8e7ff3) |
| The original types commands into all terminals | "multi-execution" mode; the help says it types commands to all terminals, and there is an "Exit multi-execution mode" item | help text and strings at 0x1460ba9, 0x1460d83, 0x144a6f4 (evidence ev_b6b7a296b7f9b5a7e4c642cfce17072e6fed05f88e9d7d8d88bdb72c96e63aea, ev_f9dc0406848062b00e6ebad85f0677b48b53bba1a9bfe56a9baf6af603dc7b0d, ev_4b7ec2b54e611e6843d11a39e78ba8cec7666c5814a1e18527213696904382e6) |
| The original pastes to every terminal with | `Ctrl+Shift+Insert` | help text (evidence ev_4b7ec2b54e611e6843d11a39e78ba8cec7666c5814a1e18527213696904382e6) |
| The original can copy the terminal activity to a text file | a "copy all terminal activity to a file" action | strings at 0x142339f (evidence ev_51b2c0f7afbbf2dc9f6705088152d207880241680e3337e81b327cc60105b092, ev_32eecfb37310cb3ddb6b7b63053b14f5ecd551fb457f2eb90ae063e166de6ab7) |
| The original has a "Paste delay" control | the help describes a line-by-line delay for large pastes on slow servers | strings at 0x144e9cb and the help text (evidence ev_b0be32163d4219248134276cdfd440c6e36a836235ca7af198bbee7c5f7d0b15, ev_34de26ea91364ad9ddd0c2f7ff999db1d5398977f8b5d6d1d85e333718207da6) |
| The original's paste-delay drop-down | `Auto`, `no delay`, `10 ms` … `100 ms` in steps of 10, `200 ms`, `360 ms` | the drop-down text at 0x144ea68 (evidence ev_f5d3865aead151971b5a9f32948000c3b1537d42a44f42085c483ce357a5e29b) |
| The original's paste-delay default | `Auto`, so nothing is written and the delay is 0 ms | function 0x8b9f40 (settings loader); the drop-down starts on ItemIndex 0 (evidence ev_c967fccce2d1167632f3e041084d8c980dd0289c1fccfde52cf53a4518852094, ev_1a797c5de89c2fca892e9201ee7782bb21fdfac6ce85bd3e0ca4ed65470c4fda, ev_536a74cb2872025a1098f43ba1fafaeaa4d14cad89392e0312259a8ac37ccd47) |
| How the original stores the delay | the number that stands behind the space in the drop-down text goes into the INI key `MobaPasteDelay` (`"360 ms"` → `360`; `Auto` and `no delay` write nothing) | function 0x8b9f40, the writer at 0x8ba680 and the split at 0x8ba6e7 (evidence ev_3a4ec269e8e5af2c83f76db19e9729a25bbf9cab087a29e9c8bdd4c1f6152a49, ev_14109d9d1cca02d64bccc3dda3b4af2e97a803de1211e77749d7c722df961841) |

Rebuild decisions for these four features:
| Rule | Value | Source |
|---|---|---|
| Find in terminal | a find box above the terminal; it searches the whole history (the scrollback plus the screen), oldest line first, and shows the number of matches, the number of history lines, a "case sensitive" tick, and buttons for the previous and next match. `Ctrl+F` opens it. | own design, from the "Find in terminal" item above |
| Match rows | a match's row counts from the oldest line of the history, so row 0 is the first line that ever scrolled off the screen. Scrolling to a match puts that line at the top of the screen. | own design |
| Multi-execution mode | a tick in the terminal menu and `Ctrl+Shift+M` turn it on and off, and the toolbar's `다중 실행` button turns it on and off as well. While it is on, what is typed goes to every open terminal. A password typed at a login prompt is never sent to the other terminals. A banner is drawn in a strip above the terminal (the terminal starts below it, so its first line stays free), and every pane of a split whose terminal is running gets the sign `⇉ N` in its bottom right corner, N being the number of terminals that receive what is typed. | own design, from the multi-execution help above (see the Multi-execution mode section) |
| Paste to all terminals | `Ctrl+Shift+Insert` pastes into every open terminal, whatever multi-execution mode says. A plain paste (`Ctrl+V`, the right-click paste, `Ctrl+Shift+V`) stays in the terminal in front, even while the multi-execution mode is on. | own design, from the `Ctrl+Shift+Insert` help above (see the Multi-execution mode section) |
| Paste delay | a drop-down with the same choices as the original: `Auto`, `no delay`, 10 ms … 100 ms in steps of 10, 200 ms and 360 ms. The chosen item is kept by its place in the list, the same way the original keeps it, so `Auto` is item 0 and `360 ms` is item 13. When the item means more than no pause, a pasted text is sent line by line, one line every so many milliseconds; the program is never blocked while it waits. | the drop-down above |
| Paste-delay default | `Auto` (item 0), which is the item the original starts on. `Auto` and `no delay` both mean no pause, so the text goes out in one piece. The first line goes out at once; every line after it waits for the delay. | the default above |
| Queued paste lines keep their terminal | a line that waits in the queue goes to the terminal it was pasted into, even when the person has changed to another tab in the meantime | own design |
| Terminal logging | the setting is `LogTerminalActivity` in the original's INI (string at 0x8f4a78, read by 0x8f125c). In the rebuild the log is turned on and off per terminal with a button under the terminal, and the path of the file is shown there. Every terminal writes the bytes it receives into a text file, one file per terminal, named `<program>-<time>.log`, in a `logs` folder beside the settings. A restarted tab keeps writing to the same file. The file holds the text the terminal received: each read is passed through `String::from_utf8_lossy`, so a byte that is not UTF-8 becomes U+FFFD, and a character split between two reads becomes U+FFFD too. The colour and cursor codes are kept, since they are ASCII. | the setting key above, evidence ev_e337bdd4dbbadaaadd6039b39e69dfa30d05663eb5c64bfcdf907bdb02b795b6, ev_856d78a61c393ab4dadbf7bd4025a694ad97839227d8fc21d37320438da6d59d |

## Where a keystroke or a paste goes (the routing rules)
| Rule | Value | Source |
|---|---|---|
| A paste with nothing special on goes to | the terminal in front, and to no other one | own design |
| A paste with `Ctrl+Shift+Insert` goes to | every open terminal, the one in front included, each of them exactly once | the `Ctrl+Shift+Insert` help above |
| A keystroke with multi-execution mode on goes to | every open terminal, each of them exactly once | the multi-execution help above |
| A password never leaves its terminal | a password typed at a login prompt stays in that terminal, even when multi-execution mode is on | own design |
| A password is recognised from the prompt alone | `is_password_prompt` reads the last line only: trailing spaces are dropped and the line ends with `password:` or holds `'s password:`, or it ends with a colon (`:` or `：`) and names `암호` or `비밀번호`, so English and Korean prompts (`Password:`, `(root@10.1.0.5) 암호:`, `비밀번호:`, `암호：`) are recognised alike. The test is wide on purpose — blocking a broadcast must catch every password question — so a prompt for a new or repeated password (`New password:`, `새 암호:`, `새암호:`, `암호 변경:`, `비밀번호 확인:`) is a password as well and what is typed there stays in its own terminal. The file browser only keeps the password for later; without a browser the password is still recognised and still stays where it was typed | own design |
| A slow paste lets the lines out one after the other | the first line goes out at once, every line after it waits for the delay; the line keeps the terminal it was pasted into, even when the person changes tab in the meantime | own design |
| `Ctrl+Shift+M` never reaches the shell | the terminal reads it and leaves it, so the shell does not see the key | own design |
| A plain paste with the multi-execution mode on goes to | the terminal in front only | own design, from the multi-execution help above: the commands are *typed* to all terminals, the paste needs `Ctrl+Shift+Insert` |
| A mouse report goes to | the terminal under the mouse only, even while the multi-execution mode is on | own design: a mouse report belongs to the terminal that was clicked |
| The terminal in front gets the bytes | always, even when they are broadcast to the other terminals as well | own design; before, the terminal being typed in did not receive the broadcast bytes, which was a bug |

Rebuild: these rules live in `src/routing.rs`, so they can be tested on their own.

## Split screen (several terminals at the same time)
| Rule | Value | Source |
|---|---|---|
| The original offers four terminal layouts | `Single terminal mode`, `2 terminals mode (vertical split)`, `2 terminals mode (horizontal split)`, `4 terminals mode` | the four captions in the original's View menu: 0x146b93b, 0x146b9c9, 0x146ba60, 0x146baec (the resource data puts a one-byte `!` or `#` marker in front of the two split captions) (evidence ev_c06bea7fea5f530b90fdbe538e0bbc0850ac771035225564b2b83a4178dd653b, ev_33701a22f9aa4588d90e5e7a74614dc4e938b659fa7b13a61135c18c590059c1) |
| Where the mode is chosen | in the `View` menu, as four radio items, so only one mode is shown at a time | the menu item `Display1` with the caption `View` at 0x146b8e1; the four items carry `GroupIndex` 2 at 0x146b959, 0x146b9ec, 0x146ba85, 0x146bafd (evidence ev_33701a22f9aa4588d90e5e7a74614dc4e938b659fa7b13a61135c18c590059c1) |
| The names the original gives the items | `Singleterminalmode1`, `N2terminalsmodeverticalsplit1`, `N2terminalsmodehorizontalsplit1`, `N4terminalsmode1` | the same menu data at 0x146b91e, 0x146b9a3, 0x146ba38, 0x146bad2 |
| The names the original gives the handlers | `BtnSplitNoClick`, `BtnSplitVertClick`, `BtnSplitHorizClick`, `BtnSplit4Click` | the `OnClick` entries at 0x146b987, 0x146ba1a, 0x146bab3, 0x146bb2b; the code of the first two is at 0x009bda1c and 0x009bdd58 (evidence ev_aee7ed8493b12537a65a3c6ffafa4e6ef3a1260ce6a48944e7c18c335325d11e, ev_1f237fc6f50e9eafe2096fcb6f71dc8e0efd4f9f3400fb71c9087a5756ffcd60, ev_1eb45d5fa3b241ba5c57684adf7f56b1f6405600831ab679cc858df2457538ec) |
| Which way a split is named | after the direction of the dividing line: a "vertical split" puts the two terminals side by side, a "horizontal split" puts them one above the other | the original's own component names: the vertical divider `SplitVertHaut` (0x145e10b) with the panels `PanHautGauche` (left) and `PanHautDroite` (right); the horizontal divider `SplitHoriz` (0x145e019) with `PanHaut` (top) and `PanBas` (bottom) (evidence ev_2ee3d089c3b4a9df7160852212747b0fa6f68bdcd88155fa2d48e09efc3f32d9, ev_c06bea7fea5f530b90fdbe538e0bbc0850ac771035225564b2b83a4178dd653b) |
| The 4-terminal mode is | a 2x2 grid: `PanHautGauche` (top left), `PanHautDroite` (top right), `PanBasGauche` (bottom left), `PanBasDroite` (bottom right) | the form data at 0x145e353, 0x145e162, 0x145e619, 0x145e809 (evidence ev_6e3c61c291cd5bfcd6c08b2ba80e730fb3613a86468be1d634f2d525365233d9, ev_97b97333e8271be7154c59b864828a23009bfed67c08cb15184cc62172a8d21a) |
| The dividers are | three splitter controls: `SplitHoriz` is horizontal (`Height` 6, `Cursor` crVSplit, `Align` alBottom), `SplitVertHaut` and `SplitVertBas` are vertical (`Align` alRight) | the form data at 0x145e00d and 0x145e5b7 (evidence ev_6e3c61c291cd5bfcd6c08b2ba80e730fb3613a86468be1d634f2d525365233d9, ev_97b97333e8271be7154c59b864828a23009bfed67c08cb15184cc62172a8d21a) |
| The divider can be dragged | yes — every splitter's `OnMoved` event is `SplitModeResize`, so the panes follow the line | the form data at 0x145e06e, 0x145e149, 0x145e600 |
| What the single-terminal handler does | hides the splitters and their panels, puts 0 into the field at offset 0xe828 and lays the terminal out again | the handler `BtnSplitNoClick` at 0x009bda1c: `*(undefined4 *)(iStack_8 + 0xe828) = 0;` (evidence ev_aee7ed8493b12537a65a3c6ffafa4e6ef3a1260ce6a48944e7c18c335325d11e) |
| Where the original keeps the chosen mode | in that field of the main window at offset 0xe828, at runtime only. The mode is not saved: the program's stored strings hold no `Moba*Split*` name, and the only `Split*` names are the window controls and the `Split` toolbar button. | the two handlers write into the field (0x009bda1c writes 0, `BtnSplitVertClick` at 0x009bdd58 writes a value); the key search (evidence ev_85feaba2220fa0dfd321caf1594c3087866400760f0f6c8616fa1672288dcf93, ev_935aa3608b5df297c7cb2d77ead4ce43fb08a77d16fcd15e9661c69c68b7cbfb, ev_c5bbe00274fde6f99c3cc44231e758147d01191997b5a0113b4fd1dbc4591cfe) |

No picture of the original in a split layout exists in this project (capture/window.png and reference/picture-1.png both show one terminal), so the layout above comes from the original's form data, not from a screenshot.

Rebuild decisions for the split screen:
| Rule | Value | Source |
|---|---|---|
| The four modes | the same four, in the same order, and the original's names are kept next to the code in `src/split.rs` | the four names above |
| The names in the rebuild's menu | `1개 터미널`, `2개 터미널 (세로 분할)`, `2개 터미널 (가로 분할)`, `4개 터미널`; each item shows the original's caption as its hover text | own choice: the program speaks Korean; the hover texts are the original's own captions (the four names above) |
| Which way a split is named | the original's: the "vertical split" is the two terminals side by side, the "horizontal split" is one above the other | the naming rule above |
| Where the mode is chosen | in the **보기 메뉴의 화면 분할** — the `화면 분할` submenu of the `보기` (View) menu; the **분할** button in the toolbar opens the same list. The chosen mode is ticked. | own design, from the View menu of the original above (caption `View` at 0x146b8e1) and from its `Split` toolbar button |
| Where the mode is kept | in the program's own settings file under the key `split_mode` | own design: the original keeps its mode at runtime only (see above), so the rebuild's own file is the only place it can live |
| The numbers the mode is saved under | 0 = one terminal, 1 = vertical split, 2 = horizontal split, 3 = four terminals | own design (`src/split.rs`); the original holds the mode itself in a field, not a number from a list |
| A number that is not one of the four | a single terminal | own design, so a damaged settings file cannot put the program in a state it cannot draw |
| The mode is remembered between runs | yes — the next start shows the same layout | own design; the original starts again in single-terminal mode |
| Which tab goes into which pane | the tab in front always goes into the first pane; the other tabs fill the panes after it in reading order (left to right, then top to bottom) | own design, so a split never hides the terminal the user is working in |
| A pane with no terminal | it stays empty | own design |
| The divider | a 6 px bar is drawn between the panes and taken out of the area, so the panes and the bar still fill it: one bar in the two-terminal modes, one in each direction in the 2x2 grid. The user can grab the bar and drag it, so the panes can be made bigger or smaller; the middle of the bar follows the mouse, and neither pane may become smaller than 40 px | own design, from the original's three splitter controls; the original's horizontal splitter is 6 px tall (form data at 0x145e00d) |
| The divider can be dragged | yes — the bar follows the mouse, and the place of the dividers is kept while the program runs | own design; the original's splitters can be dragged (`OnMoved` = `SplitModeResize`) |
| The smallest a pane may become | 40 px | own design, so a pane that is dragged too small still shows a usable terminal |
| Where the place of the dividers is kept | in the `Split` struct, at runtime only; it is not written to any settings file | own design; the original keeps its splitter positions at runtime only (see the Split screen section above) |
| Which pane takes the keys | the pane with the focus; the other panes are drawn with a hollow cursor | own design |
| The pane with the focus is marked | a 1 px border in the accent colour `#ff8300` is drawn around the pane that has the keyboard focus; the other panes have no border | own design; the original does not mark the focused pane. `#ff8300` is the colour the sidebar already uses for the active tab marker (see the Window layout table) |

## Multi-execution mode (the MultiExec button)
| Rule | Value | Source |
|---|---|---|
| The original's toolbar has a button for the mode | `BtnMultiExecL`, next to `BtnSplitModeP` and `sBitBtn7T` | form data at 0x9597d0 (evidence ev_037d4b156c2eab1b1c05d3a140cd9fd2adce2fee60be7e58d92c716117144b1e) |
| Where the original's toolbar lists the mode | between `Split` and `Tunneling`: `Session, Servers, Tools, Sessions, View, Split, MultiExec, Tunneling, Packages, Settings, Help` | `.rsrc` strings at 0x1429668–0x1429a7f |
| What the original's label over the terminal says | `Multi-execution mode: commands are typed to all terminals (use Ctrl+Shift+Insert to paste)` | the caption of `sLabel2` at 0x1460ba9, the form data at 0x1460b40 (evidence ev_b5c3331f3f2c7094158394069ccf001d8e724b4c87192f4625ec13f8d3020aaf, ev_59ca5774296eed38e8240513e3155fd72f835355b1a95cc778ec07ad2b838203) |
| Where the original draws that label | over the terminal: `ShowCaption` and `DrawOverBorder` are on, `AutoSize` is on, `Layout` is `tlCenter` | form data at 0x1460b40 (evidence ev_b5c3331f3f2c7094158394069ccf001d8e724b4c87192f4625ec13f8d3020aaf) |
| The original's item that leaves the mode | a `TsBitBtn` named `sBitBtn16` with the caption `Exit multi-execution mode`; its `OnClick` is `sBitBtn16Click` and its picture comes from `Form1.Im16` | the caption at 0x1460ce3, the form data at 0x1460c80 (evidence ev_22ab2cccfdd69bc74735e595aef4ab58485e7d3c777592f63df22b7f64c7dd7a, ev_984d299e1b6ae70b23a9b23463ea3e1f0bf5f658916ed467b2fcca371c88bf29) |
| The strings next to that item | `Paste to all terminals` and `Multi-paste` | strings at 0x1460d83 and 0x1460dbb (evidence ev_59ca5774296eed38e8240513e3155fd72f835355b1a95cc778ec07ad2b838203) |

Rebuild decisions for the multi-execution mode:
| Rule | Value | Source |
|---|---|---|
| The button in the toolbar | a button labelled `다중 실행` sits in the toolbar between the `분할` (split) button and the `설정` (settings) button. Its icon is the new `Icon::MultiExec`: one filled square on the left, three outlined squares on the right, linked by three lines. Clicking the button turns the mode on and off. | own design, drawn from the original's toolbar button `BtnMultiExecL` and the `MultiExec` entry of the original's toolbar icon list above |
| The button while the mode is on | the icon keeps the accent colour `#ff8300` instead of grey, and a 1 px line in `#ff8300` is drawn around the button | own design; the original changes the picture of its button instead (`Form1.Im16`) |
| The item in the terminal menu | the `다중 실행 모드` tick stays; while the mode is on the menu shows an extra item `다중 실행 모드 종료` that turns the mode off. The hover text of the tick shows the original's own sentence, the hover text of the new item shows the original's own caption `Exit multi-execution mode`. | own design, from the original's menu item `sBitBtn16` above |
| The banner over the terminal | while the mode is on a banner in the accent colour `#ff8300` is drawn in a strip above the terminal area (one terminal or a split). The room for the strip is taken out of the terminal area, so the terminal starts below the banner and its first line stays free. Its text is `다중 실행 모드: 입력한 명령이 모든 터미널로 전송됩니다 (붙여넣기는 Ctrl+Shift+Insert)`. | own design, from the original's label `sLabel2` and its caption above |
| The sign in every pane of a split | every pane whose terminal is running gets a sign `⇉ N` in its bottom right corner, in the accent colour, where N is the number of terminals that receive what is typed. | own design: the original has no such sign; the rebuild adds it so the simultaneous input of a split is visible |
| A plain paste | a plain paste (`Ctrl+V`, the right-click paste, `Ctrl+Shift+V`) stays in the terminal in front, even while the mode is on. Only `Ctrl+Shift+Insert` reaches every terminal. | own design, from the original's help sentence above: the commands are *typed* to all terminals, and the paste needs `Ctrl+Shift+Insert` |
| A mouse report | a mouse report (a click, a wheel or a motion reported to a remote program that asked for mouse tracking) goes only to the terminal under the mouse, never to the other terminals, even while the mode is on | own design: a mouse report belongs to the terminal that was clicked |
| The terminal in front | the terminal in front always receives the bytes, even when they are broadcast to the other terminals as well | own design; before, the terminal being typed in did not receive the broadcast bytes, which was a bug |
| A password | unchanged: a password typed at a login prompt never leaves its own terminal, and a paste at a password prompt counts as a password too | own design, from the routing rules above |

## Added while building
| Rule | Value | Source |
|---|---|---|
| Terminal text size | 10 pt drawn at 15 px (1.5 px per pt) | measured on capture/window.png: 8.3 px per character, 17.7 px per row |
| Toolbar captions of the two session buttons | the original's `Session` (new session) and `Sessions` (address book) are both `세션` in Korean, so the rebuild labels them `새 세션` and `주소록` | own design, from the toolbar strings above |
| Hint text in an empty input box | drawn in `HINT` `#6a6a6a`, darker than the dim text `#9d9d9d`, so it is never mistaken for a typed value | own design |
| Empty folder in the session list | no body under its header (no stub of the indent line); `비어 있음` in hint colour after the folder name | own design |
| Saved sessions on the start screen | one row per session as wide as the three big buttons: icon, name, address dimmed, folder on the right; the row lights up with an accent outline under the mouse; a click connects | own design |
| Font of the menus, lists and dialogs | Hangul in the proportional UI text is drawn with Malgun Gothic (D2Coding only as its fallback), so digits and Hangul share one size and baseline; the terminal and monospace text keep D2Coding first | own design |
| `+ 새 세션` / `+ 새 폴더` | full-size buttons with padding, with room above and below them | own design |
| Session details box with nothing selected | keeps its `세션 정보` title bar, with a two-line hint in hint colour under it | own design |
| Empty pane of a split | filled with the terminal background and says `빈 칸 · 탭을 더 열면 이 칸에 표시됩니다` in hint colour in its middle | own design |
| Session editor's bottom | the note `확인을 누르면 세션이 주소록에 저장됩니다.` has its own line at 12 px above the buttons; `확인` is the filled main button; the port's reset button reads `기본값으로` and is greyed out while the port is 22 | own design |
| Server identity | first connection remembers the server key; a later change stops the connection with a warning | help text at 0x142706d (the original's default when the "validate" setting is off) |
| Address book entry types | one SSH entry (`" #109#0%"`) drives both the terminal and the file browser; the original has no separate file-transfer entry type | session-type table at 0x993f00–0x994000 (ssh/telnet/rlogin/rdp/vnc/http only; no SFTP code) |
| Legacy file-transfer line | `" #sftp#0%host%port%user%keyfile"` is read back as an SSH entry | own design, so an older sessions file still opens |
| Password reuse | a password typed at the terminal's login prompt is handed (in memory only) to the file sidebar for the same server | own design, so the person types it once |
| Mouse reporting | when the remote program turns on xterm mouse modes (X10 / press-release / button-motion / any-motion; default, UTF-8 or SGR encoding), clicks, wheel and motion go to the program; Shift+mouse keeps local selection | own design (xterm convention) |
| Word / line selection | double-click selects a word (non-space run, brackets and quotes end it), triple-click the whole line; copied when copy-on-select is on | own design |
| Alt key | Alt+key sends ESC then the character (Meta) | own design (xterm convention) |
| Copy / paste keys | Ctrl+Shift+C copies the selection, Ctrl+Shift+V pastes; neither sends ^C / ^V | own design |
| "Backspace sends ^H" | setting, default off; on → Backspace 0x08, Ctrl+Backspace 0x7F | option at 0x14225be (see Terminal table) |
| Tab title | an SSH tab shows the title the remote program sets (OSC 0/2), cut to 32 chars; a renamed tab keeps its name; local-shell tabs keep the session name | own design |
| Bookmark list clicks | single click selects (blue), double-click or Enter (list focused) connects; a "Session details" box under the list edits type, host, port, user, key with Connect / Save / Revert | own design (the original opens a session on double-click) |
| Shell entry named like a server | a local-shell bookmark whose name is an address opens in the details box and the editor as SSH, with host, port and username fields filled from the name and a note; it is stored as SSH only on Save / OK / Connect; quick connect with an address ignores such entries | own design |
| SSH client options | `-o ServerAliveInterval=60 -o ConnectTimeout=15 -o StrictHostKeyChecking=accept-new`; a host or user starting with `-` is refused | own design; accept-new matches "Server identity" above |
| No username in an SSH bookmark | connecting asks for it in an "SSH login" window (option to save it in the bookmark); the password is asked by OpenSSH in the terminal | own design |
| Changed server key | when OpenSSH stops with "REMOTE HOST IDENTIFICATION HAS CHANGED", the tab shows the key type, host and fingerprint; only an explicit "Trust the new key and reconnect" runs `ssh-keygen -R` and forgets the file browser's pinned key | own design (never trusted automatically) |
| File browser key exchange | libssh2 is built with WinCNG ECDH/ECDSA on (`.cargo/config.toml`), so servers offering only curve25519/ECDH kex work (negotiates ecdh-sha2-nistp256) | measured against OpenSSH 10.0 |
| File browser names that are not UTF-8 | A name in EUC-KR / CP949 (old Solaris servers) is shown as Hangul. Folder and rename dialogs show the text the user sees. A name typed in a folder that holds such names is written in CP949 where CP949 can hold it, otherwise in UTF-8. A download is saved under the shown name, with the characters Windows forbids in file names and the separators turned into `_`. Known limit: two remote names that show the same text (CP949 and UTF-8 `한글.txt` in one folder) save to the same local file, and the second download replaces the first. | own design |
| Split screen | four layouts (one terminal, two side by side, two one above the other, four in a 2x2 grid) with a divider between the panes; the tab in front always sits in the first pane and only the focused pane takes the keys | the original's four View menu items, its four panels and its three splitters (see the Split screen section) |
| Split mode is remembered | under the key `split_mode` in the program's own settings file, as the number 0 to 3 | own design (the original saves nothing) |
| Main theme | black (the original's colours, the default) or white; a toggle switch in the toolbar left of `종료` (caption `블랙`/`화이트`) and the `화면 › 테마` row of the settings switch it at once; saved under the key `theme` as `"dark"` or `"light"`, anything else reads as dark. The terminal keeps its own colours (background `#1e1e1e`, the ANSI palette) in both themes, so what programs print stays readable | own design, asked for by the user |
| Settings window | sections `화면`, `터미널 글꼴`, `터미널`, `붙여넣기`, `시작과 파일 목록`, `다중 실행과 기록`, each a two-column grid so the values line up; captions in Korean (`붙여넣기 지연` instead of `PASTE DELAY`; the second delay item is `지연 없음`) | own design |
| Folders of the session list at start | every folder starts closed at each launch; the open state is kept per folder path while the program runs | own design, asked for by the user |
| Open all / close all | `펴기` and `접기` on the right of the `사용자 세션` header open or close every folder, subfolders inside a closed folder included | own design, asked for by the user |
| Toast at the bottom of the content | a blue strip with white text and an `✕`; it goes away by itself after 5 s (`TOAST_SECS`, a new message restarts the clock) or at once when clicked | own design |
| Split mode at start | every launch starts with one terminal, whatever `split_mode` says; a split is chosen again for the work at hand (`Settings::at_start`) | own design, asked for by the user |
| Split panes | the divider is a 6 px bar that is drawn between the panes, and a pane with no terminal stays empty | own design (the original's splitters can be dragged) |
| Draggable dividers | the divider between the panes can be grabbed and dragged, so the panes can be made bigger or smaller: the middle of the bar follows the mouse, the cursor changes over it (a left/right arrow on the vertical bar, an up/down arrow on the horizontal one), and the bar the mouse is on is drawn in a lighter colour. In the 2x2 grid the handles are cut where the two bars cross, so the vertical bar can be dragged above and below the horizontal one and the horizontal one to the left and to the right of the vertical one. The place of the dividers is kept while the program runs and is not saved, like the original's splitter positions | own design, from the original's three splitters (`SplitVertHaut`, `SplitVertBas`, `SplitHoriz`; their `OnMoved` event is `SplitModeResize`) |
| Focused pane | the pane that has the keyboard focus is marked with a 1 px border in `#ff8300` | own design (the original does not mark it) |
| Session folders | the 사용자 세션 list shows folders as a tree, and folders may be nested. A `+ 새 폴더` button next to `+ 새 세션` adds a top-level folder. A folder's right-click menu has `이 폴더에 새 세션`, `하위 폴더 추가`, `폴더 이름 바꾸기` and `폴더 삭제`; a session's right-click menu has `폴더로 이동`, a submenu with `(최상위)` and every folder | own design (the original has the same folders in its sessions tree) |
| Folder names | trimmed, 1 to 64 characters; `\`, `[`, `]` and `=` are not allowed, because `\` separates the levels | own design |
| Deleting a folder | removes the folder and its subfolders; the sessions inside move to the folder above, and no session is deleted | own design |
| Jump host (tunnel) | session editor group `터널 (점프 호스트)`: one text box `user@host:port` (user defaults to the session's user, port to 22). Saved as field 5 of the SSH line, written only when set. The terminal runs OpenSSH with `-o ProxyCommand=` (its command line carries the legacy SHA-1 options, then `-l` for the user, `-p` and `-W [%h]:%p`) when the jump host is a plain name made of ASCII letters, digits and `.`, `_`, `-`, `+`, and with `-J` otherwise; the file browser opens a `direct-tcpip` channel on the jump host. A malformed value is refused with `점프 호스트 형식이 올바르지 않습니다` | own design (the original's gateway fields are left out) |
| Saved passwords | session editor group `로그인 비밀번호` (and `점프 비밀번호` when a jump host is set) with the tick `암호화하여 저장`. Encrypted with Windows DPAPI for the current user, stored as hex in `passwords.json` keyed `user@host:port`. A saved password is never shown; the box says `저장됨 · 바꾸려면 새로 입력`. Typed once at the matching terminal prompt, English or Korean, and given to the file browser, but never at a prompt that asks for a new or repeated password: `is_new_password_prompt` is true for the English words `new`, `retype`, `re-enter`, `again`, `confirm` and the Korean `새`, `다시`, `재입력`, `확인`, `변경`, matched word by word after the leading `(user@host)` or `user@host's` is removed, so a user or host named `new` or `confirm` does not count (the Korean words also count when written together, `새암호:`). A Korean prompt must be the plain question `암호:` or `비밀번호:`. Auto-fill is the narrow test; `is_password_prompt` above stays wide for blocking a broadcast | own design |
| Connecting a whole folder | above 10 sessions a window asks first (`N개 모두 연결` / `취소`), and each tab's file list connects when the tab is first shown. The folder's right-click menu starts with `모두 연결 (N개)` (greyed out when N = 0): every session of the folder and its subfolders opens in its own tab, in list order. An SSH session with no user name is skipped (the login window asks for one session at a time) and named in the message | own design |
| Dropped connection | a stopped tab gets a red dot on its icon and the menu item `다시 연결`. With `끊긴 SSH 연결 자동으로 다시 연결` on (default), an SSH tab whose ssh exited with 255 reconnects after 5 s, at most 3 times in a row; 60 s of a good connection resets the count | own design |
| Tab order | tabs are dragged to a new place; an orange bar shows where the tab lands | own design |
| Remote edit | double-click a remote file: download to `%TEMP%\ShellStation-edit`, open in the default program, upload on every settled save; status line `편집 중: N개 파일` with `편집 종료` | own design |
| Command collection | terminal menu `명령 모음…` (window) and `명령 보내기` (submenu); `snippets.json`; send to the terminal in front or to all | own design |
| Terminal palettes | `PuTTY (기본)`, `Solarized Dark`, `Dracula`, `One Dark`, `Tango`; settings key `palette` | own design |
| Update check | at start (setting `check_updates`) and `도움말 › 업데이트 확인`, GitHub latest release via curl.exe. `정보` window: `지금 업데이트` downloads the setup (installed copy) or the portable exe; `설치하고 다시 시작` runs the setup with `/SILENT` and closes the program, which the installer starts again | own design |
| Start screen list | the 10 sessions connected last (`recent` in settings.json), first two numbers of an IPv4 address shown as `*.*` | own design |
| Renaming a folder | renames the subfolders with it, and their sessions move along | own design |
| Dragging a session | a session dragged onto a folder row moves into that folder; onto another session row it moves into that row's folder; onto the 사용자 세션 header or the empty space under the last row it moves to the top level. A drop on the folder the session is already in changes nothing. The drop target is outlined in `#ff8300`, and the session's name follows the pointer while it is dragged. Single click, double click and the right-click menu of a session keep working | own design |
| Serial port sessions | a third session type `시리얼` (editor, details box, quick connect `COM3` / `COM3:9600`). The terminal opens the port itself (no program): port, speed (default 115200, list 300..921600 or any number), data bits 5..8, parity 없음/홀수/짝수, stop bits 1/2, flow control 없음/XON/XOFF/RTS/CTS. Saved as ` #serial#0%port%speed%data%parity%stop%flow` (parity `N`/`O`/`E`, flow `none`/`xonxoff`/`rtscts`). One port is open in one tab at a time; a port in use and a missing port get their own messages. The original has serial sessions too, but its line format is not in the capture | own design |
