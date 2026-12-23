// node --test tests/instant.test.ts (npm test)
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { instantAnswer } from '../src/lib/instant.ts';

const now = new Date(2026, 11, 23, 21, 0);
const answer = (t: string) => instantAnswer(t, now)?.answer ?? null;

test('sums', () => {
	const cases: Record<string, string> = {
		'2+2': '4',
		'0.1 + 0.2': '0.3',
		'12 * (3 + 4) =': '84',
		'2^10': '1,024',
		'-2^2': '-4',
		'2^-1': '0.5',
		'18% of 240': '43.2',
		'350 + 20%': '420',
		'350 - 20%': '280',
		'100 * 5%': '5',
		'sqrt(2)': '1.41421356237',
		'sqrt 16 + 1': '5',
		'2 pi': '6.28318530718',
		'3,5 * 2': '7',
		'1,234 + 1': '1,235',
		'1 234,5 + 1': '1,235.5',
		'5!': '120',
		'17 mod 5': '2',
		'10 ÷ 4': '2.5',
		'3 × 4²': '48',
		'what is 7*6?': '42',
		'(2+3': ''
	};
	for (const [q, a] of Object.entries(cases)) if (a) assert.equal(answer(q), a, q);
});

test('what is not a sum gets no answer', () => {
	for (const q of ['2024', 'hello', '2026-12-24', '06 12 34 56 78', '1/0', 'c++', 'x', 'e', 'notes 2', 'a+b', '50%', '5 km', '-', '3 mai', 'log'])
		assert.equal(answer(q), null, q);
});

test('units', () => {
	const cases: Record<string, string> = {
		'5 km in miles': '3.106856 miles',
		'1 mile to km': '1.609344 km',
		'72f to c': '22.22 °C',
		'72 °F in celsius': '22.22 °C',
		'0 K to °C': '-273.15 °C',
		'-40 c to f': '-40 °F',
		'180 lb in kg': '81.64663 kg',
		"5'11 in cm": '180.34 cm',
		'5 ft 11 in in cm': '180.34 cm',
		'2h30 in minutes': '150 minutes',
		'1 h 45 min to hours': '1.75 hours',
		'1 GiB in MB': '1,073.742 MB',
		'100 km/h to mph': '62.13712 mph',
		'2 cups in ml': '473.1765 ml',
		'3,5 kg en g': '3,500 g',
		'20 m2 in ft2': '215.2782 ft²'
	};
	for (const [q, a] of Object.entries(cases)) assert.equal(answer(q), a, q);
	for (const q of ['5 km in kg', '5 in to', 'book in km', '5 to 6', 'go to km']) assert.equal(answer(q), null, q);
});

test('the time somewhere else', () => {
	const at = new Date(Date.UTC(2026, 11, 23, 20, 0));
	assert.equal(instantAnswer('time in tokyo', at)?.answer, '05:00');
	assert.equal(instantAnswer('new york time', at)?.answer, '15:00');
	assert.equal(instantAnswer('heure à montréal', at)?.answer, '15:00');
	assert.equal(instantAnswer('3pm paris in tokyo', at)?.answer, '23:00');
	assert.equal(instantAnswer('9:00 sf to paris', at)?.answer, '18:00');
	assert.equal(instantAnswer('20h paris in tokyo', at)?.answer, '04:00 the next day');
	for (const q of ['time in nowhereland', 'full time', 'time', 'summer time']) assert.equal(instantAnswer(q, at), null, q);
});

test('dates', () => {
	assert.equal(answer('days until christmas'), '2 days');
	assert.equal(answer('days until 1 january'), '9 days');
	assert.equal(answer('jours avant 14 juillet 2027'), '203 days');
	assert.equal(answer('in 10 days'), 'Saturday 2 January 2027');
	assert.equal(answer('3 weeks ago'), 'Wednesday 2 December 2026');
	assert.equal(answer('what day is 14 july 2027'), 'Wednesday 14 July 2027');
	assert.equal(answer('between 1 march 2027 and 1 april 2027'), '31 days');
	assert.equal(answer('week number'), 'Week 52');
	assert.equal(answer('what day is 31 february'), null);
});

test('colours', () => {
	assert.equal(answer('#7c5cff'), 'rgb(124, 92, 255)');
	assert.equal(answer('#fff'), 'rgb(255, 255, 255)');
	assert.equal(answer('rgb(124, 92, 255)'), '#7c5cff');
	assert.equal(answer('#12'), null);
});

test('a date, an hour and a short month', () => {
	for (const t of ['24/12/2026', '12/25/26', '10:30', '16:9']) assert.equal(answer(t), null, t);
	assert.equal(answer('6 : 2'), '3');
	assert.equal(answer('20 c in k'), '293.15 K');
	assert.equal(instantAnswer('in 1 month', new Date(2027, 0, 31, 9))?.copy, '2027-02-28');
	assert.equal(instantAnswer('1 year ago', new Date(2028, 1, 29, 9))?.copy, '2027-02-28');
});
