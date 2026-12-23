import { expect, it } from 'vitest';
import { failure, IDLE, LOADING, messageOf, success, valueOf } from './remoteData';

it('only a success has a value, and only a failure has a message', () => {
    expect([IDLE, LOADING, success(0), failure('boom')].map(valueOf)).toEqual([undefined, undefined, 0, undefined]);
    expect([IDLE, LOADING, success(0), failure('boom')].map(messageOf)).toEqual([undefined, undefined, undefined, 'boom']);
});
