# charmbracelet/vhs tape
# Render with: vhs fanout-wasm-build.tape   (from a consortium-tests checkout's
#              parent shell; the tape cds into it hidden)
# Produces:   fanout-wasm-build.gif (drop into ../fanout-wasm-build.gif)
#
# A distributed Nix build — a merge sort as 15 derivations — across 8
# unkernel wasm microVMs in one Node process, run twice on the same guests:
# Nix's own `builders` (the host dispatches every build and receives every
# output) and peer-to-peer scatter-gather (guests pull intermediates from
# each other; the host gathers the root). Recorded live; every timestamp in
# the output is the run's own.

Output ../fanout-wasm-build.gif

Set Shell zsh
Set FontSize 13
Set Width 800
Set Height 1000
Set Padding 20
Set TypingSpeed 30ms

Hide
Type "cd ~/Repositories/consortium-tests && clear"
Enter
Show

Type "nix run .#fanout-wasm-build -- --count 8 > report.json"
Enter
Wait+Screen@300s /scatter: [0-9.]+ s, /
Sleep 4s

Type "jq -c '.hub, .scatter | {mode, makespan_s, guests_used, requester_outputs}' report.json"
Enter
Sleep 5s

Hide
Type "rm -f report.json"
Enter
