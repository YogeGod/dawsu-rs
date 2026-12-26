#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

local_dir=~/.local
share_dir=${local_dir}/share

create_desktop() {
    # The desktop looks for start menu entries where XDG_DATA_HOME points, when that is set.
    desktop_dir=${XDG_DATA_HOME:-$share_dir}/applications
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
        install -DTm644 "$dawsu_desktop_file" "${desktop_dir}/${dawsu_desktop_file}"
    fi

    echo "Created desktop entry successfully in ${desktop_dir}/${dawsu_desktop_file}"
}

# `install` makes the folders, and with -T it replaces a link instead of what is behind it.
install_icon() {
    icon_dir=${share_dir}/icons
    icon_file=dawsu.png

    install -DTm644 $icon_file "${icon_dir}/${icon_file}"

    echo "Installed icon successfully in ${icon_dir}/${icon_file}"
}

copy_binary() {
    dawsu_dir=${share_dir}/dawsu

    install -DTm755 bin/dawsu.bin "${dawsu_dir}/dawsu.bin"

    echo "Installed binary successfully in $dawsu_dir"
}

install_dawsu() {
    binary_dir=${local_dir}/bin
    script_file=dawsu

    install -DTm755 $script_file "${binary_dir}/${script_file}"

    echo "Installed dawsu successfully in ${binary_dir}/${script_file}"
}


create_desktop
install_icon
copy_binary
install_dawsu
