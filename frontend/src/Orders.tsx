import { useCallback, useEffect, useState } from 'react';
import { addOrder, forgetOrder, orderFile, readOrders, type Order } from './agent';
import { Compare } from './Compare';
import { fileName } from './questions';

const dayOf = (ms: number) => new Date(ms).toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' });

interface Props {
  /** The files belong to the design as it is, so they can be what was sent. */
  current: boolean;
  /** The fab that the board is made for, as a name to begin with. */
  fab: string;
}

/** What the user sent to a fab, kept with the design that it was made from. */
export function Orders({ current, fab }: Props) {
  const [orders, setOrders] = useState<Order[]>([]);
  const [name, setName] = useState<string | null>(null);
  const [shown, setShown] = useState<Order | null>(null);
  const [removing, setRemoving] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const act = useCallback(
    (work: Promise<unknown>) =>
      work
        .then(readOrders)
        .then(setOrders)
        .then(
          () => {
            setProblem(null);
            return true;
          },
          (e: Error) => {
            setProblem(e.message);
            return false;
          },
        ),
    [],
  );
  useEffect(() => void act(Promise.resolve()), [act]);
  return (
    <div className="orders">
      {problem && (
        <p className="bad" role="alert">
          {problem}
        </p>
      )}
      {name !== null ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) void act(addOrder(name.trim())).then((kept) => kept && setName(null));
          }}
        >
          <label>
            Name of the order
            <input type="text" className="field" autoFocus maxLength={100} value={name} onChange={(e) => setName(e.target.value)} />
          </label>
          <p>Tamra keeps the files and the design under this name, on this computer. It sends nothing.</p>
          <div className="buttons">
            <button type="submit" className="button main" disabled={!name.trim()}>
              Keep
            </button>
            <button type="button" className="button" onClick={() => setName(null)}>
              Cancel
            </button>
          </div>
        </form>
      ) : (
        current && (
          <button type="button" className="button" onClick={() => setName([fab, dayOf(Date.now())].filter(Boolean).join(', '))}>
            I sent these files to the fab
          </button>
        )
      )}
      {orders.length > 0 && (
        <details>
          <summary>Sent to a fab ({orders.length})</summary>
          <ul>
            {orders.map((order) => (
              <li key={order.id}>
                <strong>{order.name}</strong>
                <span>Kept on {dayOf(order.at)}</span>
                {order.files.map((file) => (
                  <a key={file} href={orderFile(order.id, file)} download={fileName(file)}>
                    {fileName(file)}
                  </a>
                ))}
                <div className="buttons">
                  <button type="button" className="button" onClick={() => setShown(order)}>
                    What changed since?
                  </button>
                  {removing === order.id ? (
                    <button
                      type="button"
                      className="button danger"
                      autoFocus
                      onBlur={() => setRemoving(null)}
                      onClick={() => void act(forgetOrder(order.id)).then(() => setRemoving(null))}
                    >
                      Delete what was kept?
                    </button>
                  ) : (
                    <button type="button" className="button" onClick={() => setRemoving(order.id)}>
                      Delete
                    </button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </details>
      )}
      {shown && <Compare of={`orders/${shown.id}`} title={`Changed since “${shown.name}”`} onClose={() => setShown(null)} />}
    </div>
  );
}
