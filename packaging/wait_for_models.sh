# shellcheck shell=bash
# Sourced by packaging/linux/reinstall.sh, packaging/macos-v2/reinstall.sh and
# scripts/bootstrap.sh: an install is finished when Whispy can dictate, so it
# waits for the speech models the app downloads and loads at first launch.
#
#   wait_for_models <command that prints one `status` reply>
#
# Returns 0 once the models are loaded (at once for a Whispy older than the
# `models` field), 1 when the app says they failed, stops answering, or makes
# no progress for WHISPY_MODELS_STALL_S seconds (default 180). It then prints
# why on stderr; the caller ends the install.

_models_mb() {
    local kb
    kb="$(du -sk "$HOME/.whispy/models" 2>/dev/null | awk '{print $1}')" || true
    echo $(( ${kb:-0} * 1024 / 1000000 ))
}

wait_for_models() {
    local stall="${WHISPY_MODELS_STALL_S:-180}" status problem mb
    local last_mb=-1 shown_mb=-1 progress_at="$SECONDS" silent_since="" tty=""
    [ -t 1 ] && tty=1
    while true; do
        status="$("$@" 2>/dev/null || true)"
        case "$status" in
            *'"models":"ready"'*)
                [ -n "$tty" ] && [ "$shown_mb" -ge 0 ] && echo
                return 0 ;;
            *'"models":"failed"'*)
                [ -n "$tty" ] && [ "$shown_mb" -ge 0 ] && echo
                problem="$(printf '%s' "$status" | sed -n 's/.*"last_problem":"\(.*\)","trigger_mode".*/\1/p')"
                echo "${problem:-The speech models could not be loaded.}" >&2
                return 1 ;;
            *'"models":"loading"'*) silent_since="" ;;
            "")
                silent_since="${silent_since:-$SECONDS}"
                if [ $(( SECONDS - silent_since )) -ge 30 ]; then
                    echo "Whispy stopped answering while its speech models were loading." >&2
                    return 1
                fi ;;
            *) return 0 ;;
        esac
        mb="$(_models_mb)"
        if [ "$mb" != "$last_mb" ]; then
            last_mb="$mb"; progress_at="$SECONDS"
        elif [ $(( SECONDS - progress_at )) -ge "$stall" ]; then
            [ -n "$tty" ] && echo
            echo "The speech models made no progress for $stall s ($mb MB on disk)." >&2
            return 1
        fi
        # A terminal gets one live line; a log gets a line every 100 MB.
        if [ -n "$tty" ]; then
            printf '\r  Speech models: %s MB on disk (about 1160 MB in all)...' "$mb"
            shown_mb="$mb"
        elif [ "$shown_mb" -lt 0 ] || [ $(( mb - shown_mb )) -ge 100 ]; then
            echo "  Speech models: $mb MB on disk (about 1160 MB in all)..."
            shown_mb="$mb"
        fi
        sleep 1
    done
}
