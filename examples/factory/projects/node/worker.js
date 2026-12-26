const total = text => text.trim().split(/\s+/).map(Number).reduce((a,b) => a+b, 0);
if (require.main === module) console.log(total(require('node:fs').readFileSync(0, 'utf8')));
module.exports = total;
