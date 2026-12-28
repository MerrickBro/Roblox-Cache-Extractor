# Language info
language-name = English

# Tabs
music = Music
sounds = Sounds
images = Images
rbxm-files = RBXM Files
ktx-files = KTX Files
settings = Settings
about = About
logs = Logs

# Buttons
button-extract-type = Extract all of this type <F3>
button-refresh = Refresh <F5>
button-clear-cache = Clear cache <Del>
button-extract-all = Extract all <F3>
button-change-cache-dir = Choose cache folder
button-reset-cache-dir = Reset
button-change-sql-db = Choose database
button-reset-sql-db = Reset
button-change-rbx-storage-dir = Choose storage folder
button-reset-rbx-storage-dir = Reset
button-finish = Finish
button-yes = Yes
button-no = No
button-rename = Rename <F2>
button-search = Search <Ctrl+F>
button-swap = Swap assets <Ctrl+D>
button-copy-logs = Copy log to clipboard
button-export-logs = Export log to file
button-copy = Copy <Ctrl+C>
button-open = Open <Return>
button-extract-file = Extract <Ctrl+E>
button-display-image-preview = Display image previews
button-disable-display-image-preview = Stop displaying image previews
input-preview-size = Preview size

# Confirmations
confirmation-generic-confirmation-title = Confirmation
confirmation-delete-confirmation-title = Deleting files
confirmation-delete-confirmation-description = Are you sure you want to delete all files in this directory?
confirmation-filter-confirmation-title = Files are still being filtered.
confirmation-filter-confirmation-description = Are you sure you want to extract all the files while the program is still filtering the files? This will result in an unfinished extraction.
confirmation-clear-cache-title = Clearing cache
confirmation-clear-cache-description = Delete the cached files in http and sounds, the Roblox asset database and its rbx-storage folder? This cannot be undone.
confirmation-custom-directory-title = Choose a different directory
confirmation-custom-directory-description = Do you want to choose a different cache directory?
confirmation-custom-sql-title = Choose a SQL Database
confirmation-custom-sql-description = Do you want to choose a different SQL Database?
confirmation-ban-warning-title = Potential ban alert
confirmation-ban-warning-description = Editing assets in games can cause your client to behave differently leading to potential game bans! Use at your own risk. Do you understand?

# Empty state
empty-state-title = No Assets Found
empty-state-description = Run the Roblox client at least once, then click Refresh to detect cached assets.
empty-state-hint = If extraction is slow, try clearing the cache first.

# Errors
no-files = No files to list.
error-directory-detection-title = Directory detection failed!
error-directory-detection-description = Directory detection failed! Is the client installed and you ran it at least once?
error-sql-detection-title = Database detection failed!
error-sql-detection-description = Database detection failed! Is the client installed and you ran it at least once?
error-temporary-directory-title = Failed to create a temporary directory!
error-temporary-directory-description = Error: Failed to create a temporary directory! Do you have read/write access to your temp folder? If this error continues, try running as administrator
error-invalid-directory-title = Invalid directory!
error-invalid-directory-description = Please make sure the path you provided is a directory
error-invalid-database-title = Invalid database!
error-invalid-database-description = Please make sure the path you provided is an SQLite Database
generic-error-critical = Critical error

# Headings
actions = Actions
updates = Updates
language-settings = Language settings
new-updates = New updates available
downloading-update = Downloading update...
contributors = Contributors
dependencies = Dependencies
behavior = Behavior

# Checkboxes
check-for-updates = Check for updates
automatically-install-updates = Automatically install updates
use-alias = Use aliases when exporting
use-topbar-buttons = Enable toolbar
refresh-before-extract = Refresh file list before extracting
download-development-build = Use development builds to get the latest features early (These builds may be unstable)
checkbox-hide-user-logs = Hide username from logs


# Descriptions
clear-cache-description = Clear the cached files and the Roblox asset database. The Roblox client may need to download these files again.
extract-all-description = Save every category from the local cache to a folder you choose.
custom-cache-dir-description = Choose the cache folder containing the http and sounds folders.
custom-sql-db-description = Select the Roblox asset database file, usually rbx-storage.db.
custom-rbx-storage-dir-description = Select the rbx-storage folder containing the hashed files.
use-alias-description = Renaming a file in RoExtract gives it a local alias. The cached filename stays the same.
swap-choose-file = Double click a file to swap
swap-with = Double click a file to swap with "{ $asset }"
logs-description = The logs show how the program is performing, if any errors happen, they will show up here
copy-choose-file = Double click a file to copy
overwrite-with = Double click a file to overwrite with "{ $asset }"


# Statuses
idling = Ready
deleting-files = Deleting files ({ $item }/{ $total })
reading-files = Reading files ({ $item }/{ $total })
extracting-files = Extracting files ({ $item }/{ $total })
filtering-files = Filtering files ({ $item }/{ $total })
all-extracted = All files extracted
stage = Stage { $stage }/{ $max }: { $status }
swapped = Swapped { $item_a } with { $item_b }
copied = Overwritten { $item_b } with { $item_a }

# Error Statuses
failed-deleting-file = ERROR: Failed to delete ({ $item }/{ $total })
failed-opening-file = ERROR: Failed to open file
failed-not-file = ERROR: '{ $file }' Not a file
error-extracting-file = ERROR: Failed to extract: { $error }
error-check-logs = ERROR: Check logs for more details.

# Misc
no-function = (Not functional yet)
version = Version: v{ $version } (compiled at { $date })
cache-directory = HTTP  //  { $directory }
sql-database = SQLite  //  { $path }
rbx-storage-directory = Storage  //  { $directory }
no-directory = Not found
welcome = Welcome
download-update-question = Would you like to download the update?
update-changelog = Update changelog below
support-sponsor = Sponsor
support-project-donate = Support MerrickBro
setting-below-restart-required = Note: Changing the setting below requires restarting the program for it to apply.

single-file = 1 FILE
preview-toggle = PREVIEW
preview-audio = > SOUND PREVIEW
preview-model = > MODEL-VIEWER
preview-loading = Loading preview...
preview-external = Preview unavailable
preview-invalid = This file could not be previewed.
preview-open = OPEN IN MODEL-VIEWER
preview-play = PLAY
preview-pause = PAUSE
preview-stop = STOP
preview-seek = Click or drag to seek
preview-space = Space to play or pause
preview-volume = VOLUME
preview-device-error = Playback failed. Check the audio device.
