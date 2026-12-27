const path = require("node:path")

const packagesRoot = path.join(__dirname, "packages")

module.exports = {
  testEnvironment: "node",
  testMatch: ["**/*.test.ts", "**/*.test.tsx"],
  moduleFileExtensions: ["ts", "tsx", "js", "jsx", "json"],
  transform: {
    "^.+\\.tsx?$": [
      "ts-jest",
      {
        tsconfig: {
          module: "commonjs",
          moduleResolution: "node",
          esModuleInterop: true,
          jsx: "react-jsx",
          target: "ES2022",
          strict: true,
          skipLibCheck: true,
          isolatedModules: true,
        },
      },
    ],
  },
  moduleNameMapper: {
    "^(\\.{1,2}/.*)\\.ts$": "$1",
    "^@app-zum-doc/core/api$": path.join(packagesRoot, "core/src/api/index.ts"),
    "^@app-zum-doc/core/i18n$": path.join(packagesRoot, "core/src/i18n/index.ts"),
    "^@app-zum-doc/core/theme$": path.join(packagesRoot, "core/src/theme/index.ts"),
    "^@app-zum-doc/directory-api$": path.join(packagesRoot, "directory-api/src/index.ts"),
    "^@app-zum-doc/inbox-core$": path.join(packagesRoot, "inbox-core/src/index.ts"),
    "^@app-zum-doc/inbox-react$": path.join(packagesRoot, "inbox-react/src/index.ts"),
    "^@app-zum-doc/inbox-react-native$": path.join(packagesRoot, "inbox-react-native/src/index.ts"),
    "^@app-zum-doc/medication-search-api$": path.join(packagesRoot, "medication-search-api/src/index.ts"),
    "^@app-zum-doc/message-layer-security-core$": path.join(packagesRoot, "message-layer-security-core/src/index.ts"),
    "^@app-zum-doc/message-layer-security-react-native$": path.join(packagesRoot, "message-layer-security-react-native/src/index.ts"),
    "^@app-zum-doc/portal-api$": path.join(packagesRoot, "portal-api/src/index.ts"),
  },
}
