import {build} from 'esbuild'
import {mkdir,writeFile} from 'node:fs/promises'
import {createHash} from 'node:crypto'

await mkdir('dist',{recursive:true})
for (const [entry,name,title] of [['native','Native','QuotaLeaf'],['main','QuotaLeaf','QuotaLeaf · 交互预览']]) {
  const {outputFiles} = await build({
    entryPoints:[`src/${entry}.tsx`],bundle:true,minify:true,write:false,outdir:'dist',
    target:'chrome110',jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'}
  })
  const part = ext => outputFiles.find(f=>f.path.endsWith(ext)).text
  const script=part('.js').replaceAll('</script','<\\/script')
  const hash=createHash('sha256').update(script).digest('base64')
  const page = `<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-${hash}'; img-src data:; base-uri 'none'; form-action 'none'">
<title>${title}</title><style>${part('.css')}</style></head>
<body style="margin:0"><div id="root"></div><script>${script}</script></body></html>`
  const target=`dist/${name}.html`
  await writeFile(target,page)
  console.log(target, Math.ceil(Buffer.byteLength(page)/1024),'KiB')
}
