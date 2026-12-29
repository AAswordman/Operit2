"use strict";

// The manifest registers the only subpackage. Never attach a background hook.
exports.registerToolPkg = function () {
  return true;
};
