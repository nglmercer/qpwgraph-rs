import tseslint from "typescript-eslint"
import vue from "eslint-plugin-vue"
import parser from "vue-eslint-parser"

export default [
  { ignores: ["dist/**", "coverage/**"] },
  ...tseslint.configs.recommended,
  ...vue.configs["flat/essential"],
  {
    files: ["**/*.vue"],
    languageOptions: { parser, parserOptions: { parser: tseslint.parser, extraFileExtensions: [".vue"] } },
    rules: { "vue/multi-word-component-names": "off" },
  },
]
