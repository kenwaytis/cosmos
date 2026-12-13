import { spawn } from 'node:child_process';
export default function install(pi) {
  for (const tool of __TOOLS__) {
    pi.registerTool({ name: tool.name, label: tool.name, description: tool.description,
      parameters: tool.inputSchema,
      execute(_id, args, signal) {
        return new Promise((resolve, reject) => {
          const child = spawn(__EXE__, ['peer-tool'], { windowsHide: true, signal });
          let out = '', err = '';
          child.stdout.setEncoding('utf8').on('data', s => out += s);
          child.stderr.setEncoding('utf8').on('data', s => err += s);
          child.on('error', reject);
          child.on('close', code => code ? reject(new Error(err)) : resolve({ content: [{ type: 'text', text: out }] }));
          child.stdin.end(JSON.stringify({ name: tool.name, arguments: args }) + '\n');
        });
      }
    });
  }
}
