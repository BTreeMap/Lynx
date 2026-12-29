import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { brotliCompressSync, constants } from 'node:zlib'
import { defineConfig, type Plugin } from 'vite'
import react from '@vitejs/plugin-react'

// Server embeds dist/ and sends `x.br` to browsers that read it.
const compress: Plugin = {
  name: 'compress',
  closeBundle() {
    for (const file of readdirSync('dist', { recursive: true, withFileTypes: true })) {
      if (!file.isFile()) continue
      const path = join(file.parentPath, file.name)
      const bytes = readFileSync(path)
      const params = { [constants.BROTLI_PARAM_QUALITY]: 11, [constants.BROTLI_PARAM_SIZE_HINT]: bytes.length }
      const short = brotliCompressSync(bytes, { params })
      // Pictures are compressed already.
      if (short.length < 0.9 * bytes.length) writeFileSync(`${path}.br`, short)
    }
  },
}

export default defineConfig({
  plugins: [react(), compress],
  build: {
    outDir: 'dist',
  },
  server: {
    port: 5173,
    proxy: {
      '/api': {
        target: 'http://localhost:8080',
        changeOrigin: true,
      },
    },
  },
})
