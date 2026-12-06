// Writes robots.txt at build time from the site's own URL, so the sitemap and
// llms.txt addresses follow wherever the site ends up being served.
const fs = require('fs');
const path = require('path');

module.exports = function robotsTxt(context) {
  return {
    name: 'robots-txt',
    async postBuild({ outDir }) {
      const { url, baseUrl } = context.siteConfig;
      const root = `${url}${baseUrl}`.replace(/\/$/, '');
      const body = [
        '# robots.txt for the Connect Four engine docs',
        '',
        'User-agent: *',
        'Allow: /',
        '',
        `Sitemap: ${root}/sitemap.xml`,
        '',
        '# Documentation for AI agents (llmstxt.org):',
        `# ${root}/llms.txt`,
        `# ${root}/llms-full.txt`,
        '',
      ].join('\n');
      fs.writeFileSync(path.join(outDir, 'robots.txt'), body);
    },
  };
};
