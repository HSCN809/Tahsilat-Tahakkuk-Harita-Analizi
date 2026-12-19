import { defineConfig, type Plugin } from 'vite'

const DEV_ASSET_REWRITES: Record<string, string> = {
  '/home.css': '/src/home.css?direct',
  '/home.js': '/src/home.ts',
  '/il.css': '/src/il.css?direct',
  '/il.js': '/src/il.ts',
}

function ssrDevAssetsPlugin(): Plugin {
  return {
    name: 'ssr-dev-assets',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use((req, _res, next) => {
        if (!req.url) return next()
        const [pathname, search] = req.url.split('?')
        const target = DEV_ASSET_REWRITES[pathname]
        if (target) {
          req.url = search ? `${target}&${search}` : target
        }
        next()
      })
    },
  }
}

export default defineConfig({
  plugins: [ssrDevAssetsPlugin()],
  build: {
    rollupOptions: {
      input: { home: 'src/home.ts', il: 'src/il.ts' },
      output: {
        entryFileNames: (chunk) =>
          chunk.name === 'home' ? 'home.js' : chunk.name === 'il' ? 'il.js' : 'assets/[name]-[hash].js',
        assetFileNames: (asset) => {
          if (asset.names.includes('home.css')) return 'home.css'
          if (asset.names.includes('il.css')) return 'il.css'
          return 'assets/[name]-[hash][extname]'
        },
      },
    },
  },
  server: {
    proxy: {
      '^/(\\?.*)?$': {
        target: process.env.VITE_PROXY_TARGET || 'http://backend:8000',
        changeOrigin: true,
        rewrite: () => '/_ssr/home',
      },
      '/api': {
        target: process.env.VITE_PROXY_TARGET || 'http://backend:8000',
        changeOrigin: true,
      },
      '/il/': {
        target: process.env.VITE_PROXY_TARGET || 'http://backend:8000',
        changeOrigin: true,
      },
      '/metodoloji': {
        target: process.env.VITE_PROXY_TARGET || 'http://backend:8000',
        changeOrigin: true,
      },
    },
  },
})
