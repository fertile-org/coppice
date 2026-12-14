import path from 'node:path';
import { Config } from '@remotion/cli/config';

const chrome = process.env.REMOTION_BROWSER ?? '/usr/local/bin/google-chrome';
Config.setBrowserExecutable(chrome);
Config.setConcurrency(2);

Config.overrideWebpackConfig((config) => {
  const webModules = path.resolve(process.cwd(), '../../web/node_modules');
  const ownModules = path.resolve(process.cwd(), 'node_modules');
  return {
    ...config,
    resolve: {
      ...config.resolve,
      modules: [ownModules, webModules, ...(config.resolve?.modules ?? ['node_modules'])],
      alias: {
        ...(config.resolve?.alias as Record<string, string> | undefined),
        react: path.join(ownModules, 'react'),
        'react-dom': path.join(ownModules, 'react-dom'),
      },
    },
  };
});
