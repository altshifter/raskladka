#!/bin/bash
# End-to-end check of the X11 backend: real key events into an xterm on a
# virtual display. In the development container:
#   sh docker/dev.sh sh -c 'cargo build --release && bash tests/linux-e2e.sh'
export DISPLAY=:77 RASKLADKA_DIR=$(mktemp -d) XDG_SESSION_TYPE=x11 LC_ALL=C.UTF-8
printf '[apps]\nxterm = auto\n' > "$RASKLADKA_DIR/config.ini"
BIN=${BIN:-${CARGO_TARGET_DIR:-target}/release/raskladka}
OUT=$RASKLADKA_DIR/out
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$RASKLADKA_DIR"' EXIT
Xvfb :77 -screen 0 800x300x24 -noreset >/dev/null 2>&1 &
sleep 1
setxkbmap us,ru
# `cat` with ordinary terminal line editing: Enter writes the line to the file.
xterm -u8 -xrm 'XTerm*ptyInitialErase: true' -e sh -c "stty iutf8; cat > $OUT" &
XKB=$RASKLADKA_DIR/xkbgroup
rustc --edition 2021 -o "$XKB" "$(dirname "$0")/xkbgroup.rs" || exit 1
sleep 1
MAIN=$(xdotool search --class xterm | tail -n 1)
xterm -T other -e cat & sleep 1
OTHER=$(xdotool search --name '^other$' | tail -n 1)
xdotool windowfocus "$MAIN"
$BIN run &
APP=$!
sleep 1

# Physical keys by their US characters: key codes do not depend on the layout.
declare -A CODE=([' ']=65 ['-']=20 ['[']=34 [']']=35 [';']=47 ["'"]=48 ['`']=49 ['\']=51 [',']=59 ['.']=60 ['/']=61)
row() { local s=$1 c=$2 i; for ((i = 0; i < ${#s}; i++)); do CODE[${s:i:1}]=$((c + i)); done; }
row 1234567890 10; row qwertyuiop 24; row asdfghjkl 38; row zxcvbnm 52
declare -A UPPER=([':']=';' ['"']="'" ['?']=/ ['|']='\' ['!']=1 ['<']=, ['&']=7)
keys() {
  local s=$1 i c up
  for ((i = 0; i < ${#s}; i++)); do
    c=${s:i:1}; up=
    [[ -n ${UPPER[$c]} ]] && { c=${UPPER[$c]}; up=1; }
    [[ $c == [[:upper:]] ]] && { c=${c,,}; up=1; }
    if [ $up ]; then xdotool keydown 50 key ${CODE[$c]} keyup 50; else xdotool key ${CODE[$c]}; fi
    sleep .02
  done
  sleep .2
}
hotkey() { xdotool keydown 37 keydown 64 key ${CODE[$1]} keyup 64 keyup 37; sleep .3; }
# Settings changed by commands apply when another window gets the focus.
elsewhere() { xdotool windowfocus "$OTHER"; sleep .2; keys 'a'; xdotool windowfocus "$MAIN"; sleep .2; }
failed=0
check() {
  xdotool key 36; sleep .3
  local got; got=$(tail -n 1 "$OUT")
  if [ "$got" == "$2" ]; then echo "ok    $1"; else echo "FAIL  $1: want <$2> got <$got>"; failed=1; fi
}
latin() { [ "$($XKB 0)" == 0 ] || { echo 'cannot switch the layout'; exit 1; }; }

keys 'ghbdtn '; check 'wrong layout' 'привет '
if [ "$($XKB)" == 1 ]; then echo 'ok    layout switched'; else echo 'FAIL  layout not switched'; failed=1; fi
keys 'rfr ltkf '; check 'goes on in Russian' 'как дела '
latin; keys 'privet 4e kak '; check 'translit' 'привет че как '
latin; keys 'npubeT kak 9eJ|a? '; check 'look-alikes' 'привет как дела? '
$XKB 1 >/dev/null; keys 'hello world '; check 'English in Russian layout' 'hello world '
latin; keys 'hello my friend '; check 'English untouched' 'hello my friend '
latin; keys 'git commit privet '; check 'command untouched' 'git commit privet '
$XKB 1 >/dev/null; keys 'xbcnsq ghnrjk ;nj bynthtcyj '; check 'typos of neighbouring keys' 'чистый прикол это интересно '
$XKB 1 >/dev/null; keys 'djn cgbcjr: hfp ldf '; check 'colon typed as a letter' 'вот список: раз два '
latin; keys 'privet "ghbdtn rfr" poka '; check 'quotes untouched' 'привет "ghbdtn rfr" пока '
$BIN profile new Chats >/dev/null; $BIN profile use Chats >/dev/null; $BIN set translit off >/dev/null; elsewhere
latin; keys 'privet kak dela '; check 'another profile' 'privet kak dela '
$BIN profile use Основной >/dev/null; elsewhere
latin; keys 'privet kak dela '; check 'back to the main profile' 'привет как дела '
latin; keys 'ghbdtn'; hotkey z; check 'hotkey converts' 'привет'
latin; hotkey a; keys 'rjulf ns ghbltim'; hotkey x; check 'phrase hotkey, automatic mode off' 'когда ты придешь'
ps -o rss=,time= -p $APP | awk '{printf "process: %.1f MB resident, CPU %s\n", $1/1024, $2}'
exit $failed
