// The app writes its imports as Vite wants them (`#lib/when.js` for when.ts):
// the tests, run by Node alone, find the TypeScript file.
import { registerHooks } from 'node:module';

registerHooks({
	resolve(specifier, context, next) {
		try {
			return next(specifier, context);
		} catch (e) {
			if (!specifier.endsWith('.js')) throw e;
			return next(specifier.slice(0, -3) + '.ts', context);
		}
	}
});
