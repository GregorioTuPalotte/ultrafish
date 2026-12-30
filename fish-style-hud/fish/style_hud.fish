# Fish integration for fish-style-hud. Install into ~/.config/fish/conf.d/.
# Does nothing unless this fish was started by fish-style-hud.
if status is-interactive; and set -q FISH_STYLE_HUD

    # Only builtins are used, so no process is started per command.
    function __style_hud_send
        printf '\e]7777;%s;%s\a' $FISH_STYLE_HUD (string join ';' -- $argv)
    end

    function __style_hud_postexec --on-event fish_postexec
        set -l last $status
        # A leading space keeps a command private, as it does for history.
        string match -q ' *' -- $argv[1]; and return
        set -l cmd (string sub -l 2000 -- $argv[1] | string collect)
        __style_hud_send cmd $last (string escape --style=url -- $cmd | string collect)
    end

    function style-hud --description 'Control the style HUD: on, off, reset'
        switch "$argv[1]"
            case on off reset
                __style_hud_send $argv[1]
            case '*'
                echo 'usage: style-hud on|off|reset'
                return 1
        end
    end
end
