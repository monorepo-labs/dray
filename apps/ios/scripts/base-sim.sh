#!/bin/sh
# A ready iOS simulator for tasks to clone: Dray installed, paired with a dev server,
# past the notification prompt. Usage in apps/ios/PLAN.md, "Testing on a simulator".
#
#   base-sim.sh refresh <ws://host:port> <token>   build the base again, from this checkout
#   base-sim.sh clone [name] [Dray.app]            clone, boot, install a build; prints the udid
#   base-sim.sh clean                              delete every clone
#
# The base is paired with the server started by
#   DRAY_HOME=~/.dray-ios-base dray-serve --port 7461
# so start that before using a clone. A UI test sees that server only without the
# `-servers ""` launch argument most DrayUITests pass.
set -eu

BASE="Dray Base"
CLONE="Dray Base clone"
IOS=$(cd "$(dirname "$0")/.." && pwd)

# The udids of devices named exactly $1, or starting with $1 when $2 is "prefix".
udids() {
    xcrun simctl list devices | grep -E "^    $1${2:+[^(]*} \(" \
        | sed -E 's/.*\(([0-9A-F-]{36})\).*/\1/'
}

case "${1:-}" in
refresh)
    [ $# -eq 3 ] || { echo "usage: $0 refresh <ws://host:port> <token>" >&2; exit 2; }
    # Built under a name of its own, so a failed refresh leaves the old base standing.
    for u in $(udids "$BASE new"); do xcrun simctl delete "$u"; done
    # The newest runtime that takes the device: a beta one installed beside it may refuse it.
    udid=
    for runtime in ${RUNTIME:-$(xcrun simctl list runtimes | grep '^iOS' | sed -E 's/.* - (com\.apple[^ ]+).*/\1/' | tail -r)}; do
        udid=$(xcrun simctl create "$BASE new" "${DEVICE:-iPhone 17 Pro}" "$runtime" 2>/dev/null) && break
    done
    [ -n "$udid" ] || { echo "no runtime takes ${DEVICE:-iPhone 17 Pro}" >&2; exit 1; }
    cd "$IOS" && xcodegen -q
    # The test pairs for good, so it runs here and never in a suite.
    TEST_RUNNER_DRAY_URL="$2" TEST_RUNNER_DRAY_TOKEN="$3" xcodebuild test -quiet \
        -project Dray.xcodeproj -scheme Dray -destination "id=$udid" \
        -only-testing:DrayUITests/BaseSimTests/testPair
    xcrun simctl shutdown "$udid" 2>/dev/null || true
    for u in $(udids "$BASE"); do xcrun simctl delete "$u"; done
    xcrun simctl rename "$udid" "$BASE"
    echo "$BASE: $udid"
    ;;
clone)
    [ -n "$(udids "$BASE")" ] || { echo "no $BASE yet: run $0 refresh first" >&2; exit 1; }
    udid=$(xcrun simctl clone "$BASE" "$CLONE ${2:-$$}")
    xcrun simctl bootstatus "$udid" -b >/dev/null
    [ -z "${3:-}" ] || xcrun simctl install "$udid" "$3"
    echo "$udid"
    ;;
clean)
    for u in $(udids "$CLONE" prefix); do
        xcrun simctl shutdown "$u" 2>/dev/null || true
        xcrun simctl delete "$u"
    done
    ;;
*)
    sed -n 2,12p "$0" >&2
    exit 2
    ;;
esac
