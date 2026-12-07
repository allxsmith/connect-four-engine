// The play page's engine (docs/src/components/PlayEngine/wasm/c4web.wasm,
// built by scripts/build-wasm.mjs) is loaded with
// `new URL('./wasm/c4web.wasm', import.meta.url)`, so webpack copies it into
// the build with a content hash in its name. This puts it under /assets/ with
// the rest of the hashed output, where static/_headers caches it for good.
module.exports = function wasmAsset() {
  return {
    name: 'wasm-asset',
    configureWebpack() {
      return {
        module: {
          rules: [
            {
              test: /\.wasm$/,
              type: 'asset/resource',
              generator: {
                filename: 'assets/wasm/[name].[contenthash:8][ext]',
              },
            },
          ],
        },
      };
    },
  };
};
