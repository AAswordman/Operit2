// ignore_for_file: file_names

import 'package:flutter/widgets.dart';
import 'package:operit_folder_access/operit_folder_access.dart';

import '../../l10n/AppLocalization.dart';

/// Provides directory picker labels from the active application locale.
LocalDirectoryPickerStrings localDirectoryPickerCopy(BuildContext context) {
  final text = context.l10n;
  return (
    chooseFolder: text.folderPickerChooseFolder,
    storageLocations: text.folderPickerStorageLocations,
    newFolder: text.folderPickerNewFolder,
    searchFoldersHere: text.folderPickerSearchFoldersHere,
    cannotAccessLocation: text.folderPickerCannotAccessLocation,
    tryAgain: text.retry,
    folderEmpty: text.folderPickerFolderEmpty,
    noMatchingFolders: text.folderPickerNoMatchingFolders,
    selectedLocation: text.folderPickerSelectedLocation,
    locationReadOnly: text.folderPickerLocationReadOnly,
    useThisFolder: text.folderPickerUseThisFolder,
    folderName: text.folderPickerFolderName,
    enterValidFolderName: text.folderPickerEnterValidFolderName,
    create: text.create,
  );
}
