#!/bin/bash

# Torrenter Uninstallation Script - Fixed
set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
BLUE='\033[0;34m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# App info
APP_NAME="torrenter"
APP_ID="com.example.torrenter"
APP_DISPLAY_NAME="Torrenter"

echo -e "${BLUE}🗑️  Uninstalling Torrenter...${NC}"

# Get the original user info when running with sudo
if [[ -n "$SUDO_USER" ]]; then
    ORIGINAL_USER="$SUDO_USER"
    ORIGINAL_HOME=$(getent passwd "$SUDO_USER" | cut -d: -f6)
else
    ORIGINAL_USER="$USER"
    ORIGINAL_HOME="$HOME"
fi

# Define all possible installation locations
GLOBAL_INSTALL_DIR="/usr/local/bin"
GLOBAL_DESKTOP_DIR="/usr/share/applications"
GLOBAL_ICON_DIR="/usr/share/icons/hicolor"

USER_INSTALL_DIR="$ORIGINAL_HOME/.local/bin"
USER_DESKTOP_DIR="$ORIGINAL_HOME/.local/share/applications"
USER_ICON_DIR="$ORIGINAL_HOME/.local/share/icons/hicolor"

CONFIG_DIR="$ORIGINAL_HOME/.config/torrenter"
ROOT_CONFIG_DIR="/root/.config/torrenter"

# Check what's installed where
echo -e "${BLUE}🔍 Scanning for installations...${NC}"

GLOBAL_FOUND=false
USER_FOUND=false

# Check global installation
if [ -f "$GLOBAL_INSTALL_DIR/$APP_NAME" ] || [ -f "$GLOBAL_DESKTOP_DIR/$APP_ID.desktop" ]; then
    GLOBAL_FOUND=true
    echo -e "${YELLOW}📍 Found global installation${NC}"
fi

# Check user installation
if [ -f "$USER_INSTALL_DIR/$APP_NAME" ] || [ -f "$USER_DESKTOP_DIR/$APP_ID.desktop" ]; then
    USER_FOUND=true
    echo -e "${YELLOW}📍 Found user installation${NC}"
fi

if [ "$GLOBAL_FOUND" = false ] && [ "$USER_FOUND" = false ]; then
    echo -e "${YELLOW}⚠️  No installations found${NC}"
fi

# Function to safely remove file
safe_remove() {
    if [ -f "$1" ]; then
        rm "$1"
        echo -e "${GREEN}✅ Removed: $1${NC}"
    else
        echo -e "${YELLOW}⚠️  Not found: $1${NC}"
    fi
}

# Function to safely remove directory
safe_remove_dir() {
    if [ -d "$1" ]; then
        rm -rf "$1"
        echo -e "${GREEN}✅ Removed directory: $1${NC}"
    else
        echo -e "${YELLOW}⚠️  Directory not found: $1${NC}"
    fi
}

# Function to remove files from specific location
remove_installation() {
    local install_dir="$1"
    local desktop_dir="$2"
    local icon_dir="$3"
    local location_name="$4"
    
    echo -e "${BLUE}🧹 Removing $location_name installation...${NC}"
    
    # Remove binary
    safe_remove "$install_dir/$APP_NAME"
    
    # Remove desktop file
    safe_remove "$desktop_dir/$APP_ID.desktop"
    
    # Remove icons
    safe_remove "$icon_dir/scalable/apps/$APP_ID.svg"
    safe_remove "$icon_dir/48x48/apps/$APP_ID.png"
    safe_remove "$icon_dir/64x64/apps/$APP_ID.png"
    safe_remove "$icon_dir/128x128/apps/$APP_ID.png"
    safe_remove "$icon_dir/256x256/apps/$APP_ID.png"
    
    # Update desktop database for this location
    if command -v update-desktop-database &> /dev/null; then
        update-desktop-database "$desktop_dir" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache &> /dev/null; then
        gtk-update-icon-cache "$icon_dir" 2>/dev/null || true
    fi
    
    # Clean up empty directories
    safe_remove_empty_dir "$icon_dir/scalable/apps"
    safe_remove_empty_dir "$icon_dir/256x256/apps"
    safe_remove_empty_dir "$icon_dir/128x128/apps"
    safe_remove_empty_dir "$icon_dir/64x64/apps"
    safe_remove_empty_dir "$icon_dir/48x48/apps"
}

# Function to safely remove directory if empty
safe_remove_empty_dir() {
    if [ -d "$1" ]; then
        if [ -z "$(ls -A "$1")" ]; then
            rmdir "$1"
            echo -e "${GREEN}✅ Removed empty directory: $1${NC}"
        else
            echo -e "${YELLOW}⚠️  Directory not empty, keeping: $1${NC}"
        fi
    fi
}

# Ask what to remove
echo ""
REMOVE_GLOBAL=false
REMOVE_USER=false

if [ "$GLOBAL_FOUND" = true ]; then
    read -p "$(echo -e ${YELLOW}Remove global installation? [Y/n]: ${NC})" -n 1 -r
    echo
    REMOVE_GLOBAL=true
    if [[ $REPLY =~ ^[Nn]$ ]]; then
        REMOVE_GLOBAL=false
    fi
fi

if [ "$USER_FOUND" = true ]; then
    read -p "$(echo -e ${YELLOW}Remove user installation? [Y/n]: ${NC})" -n 1 -r
    echo
    REMOVE_USER=true
    if [[ $REPLY =~ ^[Nn]$ ]]; then
        REMOVE_USER=false
    fi
fi

# Check for config directories
echo ""
REMOVE_ROOT_CONFIG=false
REMOVE_CONFIG=false

if [[ -d "$ROOT_CONFIG_DIR" ]]; then
    echo -e "${YELLOW}🔍 Found old config in root directory: $ROOT_CONFIG_DIR${NC}"
    read -p "$(echo -e ${YELLOW}Remove old root config? [Y/n]: ${NC})" -n 1 -r
    echo
    REMOVE_ROOT_CONFIG=true
    if [[ $REPLY =~ ^[Nn]$ ]]; then
        REMOVE_ROOT_CONFIG=false
    fi
fi

if [[ -d "$CONFIG_DIR" ]]; then
    read -p "$(echo -e ${YELLOW}🗂️  Remove user configuration files? [y/N]: ${NC})" -n 1 -r
    echo
    REMOVE_CONFIG=false
    if [[ $REPLY =~ ^[Yy]$ ]]; then
        REMOVE_CONFIG=true
    fi
fi

# Perform removals
if [ "$REMOVE_GLOBAL" = true ]; then
    remove_installation "$GLOBAL_INSTALL_DIR" "$GLOBAL_DESKTOP_DIR" "$GLOBAL_ICON_DIR" "global"
fi

if [ "$REMOVE_USER" = true ]; then
    if [[ $EUID -eq 0 ]] && [[ -n "$SUDO_USER" ]]; then
        # Running as root but removing user files - need to handle permissions
        echo -e "${BLUE}👤 Removing user installation as $ORIGINAL_USER${NC}"
        
        # Remove user files with proper permissions
        if [ -f "$USER_INSTALL_DIR/$APP_NAME" ]; then
            sudo -u "$ORIGINAL_USER" rm "$USER_INSTALL_DIR/$APP_NAME" 2>/dev/null || rm "$USER_INSTALL_DIR/$APP_NAME"
            echo -e "${GREEN}✅ Removed: $USER_INSTALL_DIR/$APP_NAME${NC}"
        fi
        
        if [ -f "$USER_DESKTOP_DIR/$APP_ID.desktop" ]; then
            sudo -u "$ORIGINAL_USER" rm "$USER_DESKTOP_DIR/$APP_ID.desktop" 2>/dev/null || rm "$USER_DESKTOP_DIR/$APP_ID.desktop"
            echo -e "${GREEN}✅ Removed: $USER_DESKTOP_DIR/$APP_ID.desktop${NC}"
        fi
        
        # Remove user icons
        for size in scalable/apps 48x48/apps 64x64/apps 128x128/apps 256x256/apps; do
            icon_file="$USER_ICON_DIR/$size/$APP_ID"
            for ext in svg png; do
                if [ -f "$icon_file.$ext" ]; then
                    sudo -u "$ORIGINAL_USER" rm "$icon_file.$ext" 2>/dev/null || rm "$icon_file.$ext"
                    echo -e "${GREEN}✅ Removed: $icon_file.$ext${NC}"
                fi
            done
        done
        
        # Update user desktop database
        if command -v update-desktop-database &> /dev/null; then
            sudo -u "$ORIGINAL_USER" update-desktop-database "$USER_DESKTOP_DIR" 2>/dev/null || true
        fi
        if command -v gtk-update-icon-cache &> /dev/null; then
            sudo -u "$ORIGINAL_USER" gtk-update-icon-cache "$USER_ICON_DIR" 2>/dev/null || true
        fi
    else
        remove_installation "$USER_INSTALL_DIR" "$USER_DESKTOP_DIR" "$USER_ICON_DIR" "user"
    fi
fi

# Handle config removal
if [ "$REMOVE_ROOT_CONFIG" = true ]; then
    echo -e "${BLUE}🗂️  Removing old root configuration...${NC}"
    safe_remove_dir "$ROOT_CONFIG_DIR"
fi

if [ "$REMOVE_CONFIG" = true ]; then
    echo -e "${BLUE}🗂️  Removing user configuration...${NC}"
    if [[ $EUID -eq 0 ]] && [[ -n "$SUDO_USER" ]]; then
        # Remove as original user to avoid permission issues
        if [ -d "$CONFIG_DIR" ]; then
            sudo -u "$ORIGINAL_USER" rm -rf "$CONFIG_DIR"
            echo -e "${GREEN}✅ Removed: $CONFIG_DIR${NC}"
        fi
    else
        safe_remove_dir "$CONFIG_DIR"
    fi
else
    if [ -d "$CONFIG_DIR" ]; then
        echo -e "${BLUE}💾 Keeping user configuration: $CONFIG_DIR${NC}"
    fi
fi
