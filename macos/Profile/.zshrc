# Isolated Kuro session. Never rewrite the user's startup files.
typeset kuro_root="$ZDOTDIR"
unset ZDOTDIR
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"
unset HISTFILE
HISTSIZE=4000
SAVEHIST=0
PROMPT='%F{blue}❯%f '
if (( $+commands[fastfetch] )); then
  if (( COLUMNS >= 80 && LINES >= 17 )); then
    printf '\0337\033[1B\033[1C'
    /bin/cat "$kuro_root/avatar.ansi"
    printf '\0338'
    command fastfetch --config "$kuro_root/fastfetch.jsonc" --pipe false --data '                          '
  else
    command fastfetch --config "$kuro_root/fastfetch.jsonc" --pipe false --logo-type none
  fi
fi
if (( $+commands[starship] )); then
  export STARSHIP_CONFIG="$kuro_root/starship.toml"
  eval "$(command starship init zsh)"
fi
unset kuro_root
