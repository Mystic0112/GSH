#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
shots_dir="${1:?Uso: scripts/capture-shots.sh DIRETORIO-DE-SAIDA}"
target_dir="/home/heliodev/projetos/GSH-wt/target-integ"
temporary_shots="${TMPDIR:-/tmp}/gsh-shots"

mkdir -p "$shots_dir"
rm -rf "$temporary_shots"
mkdir -p "$temporary_shots"

run_test() {
    local name="$1"
    local ignored="$2"
    if [[ "$ignored" == yes ]]; then
        GSH_SHOTS_DIR="$shots_dir" CARGO_TARGET_DIR="$target_dir" ICED_TEST_BACKEND=tiny-skia \
            cargo test --workspace -- --ignored "$name"
    else
        GSH_SHOTS_DIR="$shots_dir" CARGO_TARGET_DIR="$target_dir" ICED_TEST_BACKEND=tiny-skia \
            cargo test --workspace "$name"
    fi
}

cd "$repo_root"

run_test capture_empty_rail_and_topbar_snapshots no
run_test capture_channel_footer_snapshots yes
run_test capture_workspace_settings_menu_close_and_avatar_snapshots no
run_test capture_files_menu_and_viewer_snapshots no
run_test captures_gsh_chat_edit_card_snapshot no
run_test captures_gsh_chat_message_snapshot no
run_test captures_gsh_chat_markdown_light_snapshot no
run_test captures_gsh_chat_attachments_snapshot no
run_test captures_gsh_chat_permission_snapshot no
run_test captures_gsh_chat_plan_snapshot no
run_test capture_tab_menu_snapshots yes
run_test capture_tab_status_snapshot yes
run_test capture_tab_title_snapshot yes
run_test terminal_theme_padding_snapshots yes
run_test capture_agent_graph_shell_snapshots yes
run_test topbar_island_horizontal_window_centering no

cp -a "$temporary_shots/." "$shots_dir/"

if [[ -z "$(find "$shots_dir" -maxdepth 1 -type f -name '*.png' -print -quit)" ]]; then
    printf 'Nenhum PNG foi produzido em %s\n' "$shots_dir" >&2
    exit 1
fi
