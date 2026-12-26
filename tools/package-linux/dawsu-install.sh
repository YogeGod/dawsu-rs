#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

local_dir=~/.local
share_dir=${local_dir}/share

if [ ! -d "$share_dir" ]; then
  mkdir -pv "$share_dir"
fi

create_desktop() {
    desktop_dir=${share_dir}/applications
    dawsu_desktop_script=dawsu-create-desktop.sh
    dawsu_desktop_file=dawsu.desktop

    echo "Creating desktop entry"
    chmod +x $dawsu_desktop_script
    bash ./$dawsu_desktop_script

    if command -v desktop-file-install > /dev/null; then
        echo "Validating desktop entry"
        desktop-file-validate "$dawsu_desktop_file"

        echo "Installing desktop entry"
        desktop-file-install --dir="$desktop_dir" "$dawsu_desktop_file"

        echo "Updating desktop database"
        update-desktop-database "$desktop_dir"
    else
        echo "Copying desktop entry (desktop-file-utils is not installed)"
        mkdir -p "$desktop_dir"
        cp -f "$dawsu_desktop_file" "${desktop_dir}/"
    fi

    echo "Created desktop entry successfully in ${desktop_dir}/${dawsu_desktop_file}"
}

install_icon() {
    icon_dir=${share_dir}/icons
    icon_file=dawsu.png

    if [ ! -d "$icon_dir" ]; then
        mkdir -v "$icon_dir"
    fi

    cp -f $icon_file "${icon_dir}/${icon_file}"

    echo "Installed icon successfully in ${icon_dir}/${icon_file}"
}

copy_binary() {
    dawsu_dir=${share_dir}/dawsu
    dawsu_file_dir=bin/

    if [ ! -d "$dawsu_dir" ]; then
        mkdir -v "$dawsu_dir"
    fi

    cp -rf "${dawsu_file_dir}/." "${dawsu_dir}/"

    echo "Installed binary successfully in $dawsu_dir"
}

install_dawsu() {
    binary_dir=${local_dir}/bin
    script_file=dawsu

    if [ ! -d "$binary_dir" ]; then
        mkdir -pv "$binary_dir"
    fi

    cp -f $script_file "${binary_dir}/${script_file}"

    echo "Installed dawsu successfully in ${binary_dir}/${script_file}"
}


create_desktop
install_icon
copy_binary
install_dawsu
